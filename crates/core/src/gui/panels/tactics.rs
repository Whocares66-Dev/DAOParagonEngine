//! The tactics screen's lists and rows: the paths the movie reads and writes below `GUI.SelectedChar.Tactics`, the lists it is offered
//! (`ListTactic*`, 0x00714770 to 0x00714FD0 over 0x007AEB50 to 0x007B0A80) and the preset operations on the rows. Moved from the app's
//! ui/tactics.rs (#392), whose head says what was taken from where; the app reads the tables from the install and keeps the item
//! names the world's refresh gives.

use crate::gui::views::Member;
use crate::{
    game::combat::tactics::{Tactic, TacticsData},
    scripting::value::OBJECT_INVALID,
};
use std::cell::RefCell;
use std::collections::HashMap;

/// The data tree's root of the screen's creature's tactics.
pub const TOKEN: &str = "GUI.SelectedChar.Tactics";

/// ABI_base (table 1): UseType, TargetType, AOE_Type, ShowInTactics, AbilityType, of an ability.
pub type AbilityColumns = (i32, i32, i32, i32, i32);

/// One row of a tactics table, the columns the builders read (absent read 0).
#[derive(Clone, Copy, Debug, Default)]
pub struct Row {
    pub id: i32,
    pub follower_ai: i32,
    /// 140 Type, 139 and 141 ValidForTarget.
    pub mask: i32,
    pub per_follower: bool,
    /// 137 ConditionBase, ShowOnSelf.
    pub base: i32,
    pub show_on_self: bool,
    /// 141 UseType and UseItem; 139 FilterAOE.
    pub use_type: i32,
    pub use_item: bool,
    pub filter_aoe: i32,
}

/// The four tactics tables (137 conditions, 139 base conditions, 140 target types, 141 command types) in row order, and
/// the abilities' columns as asked; made once, on the movie's first ask.
#[derive(Default)]
pub struct Tables {
    pub made: bool,
    pub conditions: Vec<Row>,
    pub bases: Vec<Row>,
    pub targets: Vec<Row>,
    pub commands: Vec<Row>,
    /// ABI_base (table 1): UseType, TargetType, AOE_Type, ShowInTactics, AbilityType, by ability.
    pub abilities: RefCell<HashMap<i32, AbilityColumns>>,
}

impl Tables {
    /// Read the tables once, with `n` giving a cell as a number (0 where none) and `rows` a table's row ids.
    pub fn make_with(&mut self, n: &dyn Fn(i32, i32, &str) -> i32, rows: &dyn Fn(i32) -> Vec<i32>) {
        if self.made {
            return;
        }
        self.made = true;
        self.conditions = rows(137)
            .into_iter()
            .map(|id| Row {
                id,
                follower_ai: n(137, id, "FollowerAI"),
                base: n(137, id, "ConditionBase"),
                per_follower: n(137, id, "GeneratePerFollower") != 0,
                show_on_self: n(137, id, "ShowOnSelf") == 1,
                ..Row::default()
            })
            .collect();
        self.bases = rows(139)
            .into_iter()
            .map(|id| Row {
                id,
                follower_ai: n(139, id, "FollowerAI"),
                mask: n(139, id, "ValidForTarget"),
                filter_aoe: n(139, id, "FilterAOE"),
                ..Row::default()
            })
            .collect();
        self.targets = rows(140)
            .into_iter()
            .map(|id| Row {
                id,
                follower_ai: n(140, id, "FollowerAI"),
                mask: n(140, id, "Type"),
                per_follower: n(140, id, "GeneratePerFollower") != 0,
                ..Row::default()
            })
            .collect();
        self.commands = rows(141)
            .into_iter()
            .map(|id| Row {
                id,
                follower_ai: n(141, id, "FollowerAI"),
                mask: n(141, id, "ValidForTarget"),
                use_type: n(141, id, "UseType"),
                use_item: n(141, id, "UseItem") != 0,
                ..Row::default()
            })
            .collect();
    }

    pub fn target_type(&self, target: i32) -> i32 {
        self.targets.iter().find(|r| r.id == target).map_or(0, |r| r.mask)
    }

    /// An ability's abi_base columns, read once with `read` (a column by its name as a number, 0 where none).
    pub fn ability(&self, a: i32, read: &dyn Fn(&str) -> i32) -> AbilityColumns {
        *self.abilities.borrow_mut().entry(a).or_insert_with(|| {
            (
                read("UseType"),
                read("TargetType"),
                read("AOE_Type"),
                read("ShowInTactics"),
                read("AbilityType"),
            )
        })
    }
}

/// The lists the screen is offered, for a creature of the party (the engine's builders, the module's head says which).
pub struct Lists<'a> {
    /// An ability's abi_base columns ([`Tables::ability`] over the install).
    pub ability: &'a dyn Fn(i32) -> AbilityColumns,
    pub tables: &'a Tables,
    pub members: &'a [Member],
    /// The party's pool, with names.
    pub pool: &'a [(u32, String)],
    pub hero: u32,
    /// The party's inventory (`ItemLocation` at party +0x20C): each item's id and its ability (item +0x660), 0 for none
    /// ([`party_items`]).
    pub party_items: &'a [(u32, i32)],
}

/// The tactics target type `Self` and `Enemy` (140), as `PartyTactics::TargetTypeToAbilityTargetBit` (0x007AC000) takes them.
const TARGET_SELF: i32 = 1;
const TARGET_ENEMY: i32 = 3; // 0x007AC000
/// The ability TargetType bits the exe maps them to: Self 1, Enemy 4, any other target type 2 (0x007AC000).
const BIT_SELF: i32 = 1;
const BIT_ENEMY: i32 = 4; // 0x007AC000
const BIT_OTHER: i32 = 2; // 0x007AC000
/// The creature `ListTacticAbilities` asks for when its argument has no number: the preset 0xFFFFFFFF (0x0071504F).
pub const LIST_TACTIC_ABILITIES_NO_CREATURE: u32 = 0xFFFF_FFFF;
/// The creature `ListTacticActions` asks for when its argument has no number: the preset 0xFFFFFFFF (0x00714E9F).
pub const LIST_TACTIC_ACTIONS_NO_CREATURE: u32 = 0xFFFF_FFFF;
/// The character `ListTacticConditions` splits its argument at, its first one only: a space, 0x20 (0x00714B65).
pub const LIST_TACTIC_CONDITIONS_SEPARATOR: char = ' ';
/// `IsCommandValid`'s "no item" (0x007B00FE compares the item with -1).
const NO_ITEM: i32 = -1;

/// `PartyTactics::TargetTypeToAbilityTargetBit` (0x007AC000).
fn ability_target_bit(target: i32) -> i32 {
    match target {
        TARGET_SELF => BIT_SELF,
        TARGET_ENEMY => BIT_ENEMY,
        _ => BIT_OTHER,
    }
}

/// The party's inventory as `PartyTactics::ListItems` (0x007AF6C0) collects it: `ItemLocation::AppendItemsTo` on the party's
/// +0x20C; here the backpack the combat tactics' check walks (Party.md reads +0x20C as the backpack), each
/// item's id and its ability.
pub fn party_items(world: &crate::world::World) -> Vec<(u32, i32)> {
    world
        .backpack(world.party())
        .iter()
        .filter_map(|&i| Some((i, world.get(i)?.item.as_ref()?.ability)))
        .collect()
}

impl Lists<'_> {
    /// The creatures the per-follower rows are made for: the party's list at +0x244 (counted by 0x0062F9B0), the pool,
    /// every follower hired (seen in play: the game offers them all, in camp too, where the party is the hero alone).
    fn party(&self) -> impl Iterator<Item = u32> + '_ {
        self.pool.iter().map(|(id, _)| *id)
    }

    fn abilities_of(&self, creature: u32) -> Vec<i32> {
        // The creature's three ability vectors (0x007199D0 for 1, 2 and 3) in turn, each in the order its abilities were
        // given (0x007AED50; the script crate's abilities.rs).
        self.members
            .iter()
            .find(|m| m.id == creature)
            .map_or_else(Vec::new, |m| {
                m.abilities.talents_spells_skills(|a| Some((self.ability)(a).4))
            })
    }

    /// 0x007B0A80: each target type the follower AI may use (140 FollowerAI) that has an action (0x007AFE80 with no base
    /// condition); a per-follower one once for each member of the party but the hero and the creature, with its id, the
    /// others with -1. The hero is not offered the Hero target (5).
    pub fn targets(&self, creature: u32) -> (Vec<i32>, Vec<i32>) {
        let (mut types, mut ids) = (Vec::new(), Vec::new());
        for r in &self.tables.targets {
            if r.follower_ai == 0 {
                continue;
            }
            if !r.per_follower {
                if (creature != self.hero || r.id != 5) && !self.actions(creature, r.id, 0).is_empty() {
                    types.push(r.id);
                    ids.push(-1);
                }
            } else {
                for m in self.party() {
                    if m != self.hero && m != creature && !self.actions(creature, r.id, 0).is_empty() {
                        types.push(r.id);
                        ids.push(m as i32);
                    }
                }
            }
        }
        (types, ids)
    }

    /// `GuiFSCommand::ListTacticTargets` 0x00714860, "<creature>": the creature `atoi` reads from the whole argument
    /// (0x007148AF, [`crate::scripting::strings::atol`]: the leading number only, clamped to a long, 0 for none) taken as unsigned, given to
    /// `ListTargets` (0x007B0A80, [`Self::targets`]); the target types are set as `_root.fsc_retval`'s int array
    /// (0x00714902), their creature ids as `_root.fsc_retval2`'s (0x00714952), each empty list as an empty array.
    pub fn list_tactic_targets(&self, args: &str) -> (Vec<i32>, Vec<i32>) {
        self.targets(crate::scripting::strings::atol(args) as u32)
    }

    /// `GuiFSCommand::ListTacticBaseConditions` 0x00714A00, "<target type>": the target type `atoi` reads from the whole
    /// argument (0x00714A3E, [`crate::scripting::strings::atol`]: the leading number only, clamped to a long, 0 for none), given to
    /// `ListBaseConditions` (0x007AF570, [`Self::base_conditions`]); the base conditions are set as `_root.fsc_retval`'s
    /// int array (0x00714A86), an empty list as an empty array.
    pub fn list_tactic_base_conditions(&self, args: &str) -> Vec<i32> {
        self.base_conditions(crate::scripting::strings::atol(args))
    }

    /// `GuiFSCommand::ListTacticConditions` 0x00714AF0, "<base> <target>": the argument split at its first space
    /// ([`LIST_TACTIC_CONDITIONS_SEPARATOR`], `wstring::find` 0x00714B73): the base is what comes before it, the target
    /// type what comes after, each read with `ForScript_StringToInt` (0x00714B92, 0x00714BC2, [`crate::scripting::strings::wcstol`]: base
    /// from the prefix, the leading number only, clamped to a long, 0 for none). With no space `find` answers npos, so
    /// both are the whole argument (substr(0, npos), substr(npos + 1 = 0)). Given to `ListConditions` (0x007AEB50,
    /// [`Self::conditions`]); the conditions are set as `_root.fsc_retval`'s int array (0x00714C22), their creature ids
    /// as `_root.fsc_retval2`'s (0x00714C72), each empty list as an empty array.
    pub fn list_tactic_conditions(&self, args: &str) -> (Vec<i32>, Vec<i32>) {
        let (base, target) = match args.find(LIST_TACTIC_CONDITIONS_SEPARATOR) {
            Some(at) => (&args[..at], &args[at + LIST_TACTIC_CONDITIONS_SEPARATOR.len_utf8()..]),
            None => (args, args),
        };
        self.conditions(
            crate::scripting::strings::wcstol(base),
            crate::scripting::strings::wcstol(target),
        )
    }

    /// 0x007AF570: each base condition (139) the follower AI may use, valid for the target's type (ValidForTarget & 140
    /// Type) and with at least one condition (0x007AEB50).
    pub fn base_conditions(&self, target: i32) -> Vec<i32> {
        let mask = self.tables.target_type(target);
        if mask == 0 {
            return Vec::new();
        }
        self.tables
            .bases
            .iter()
            .filter(|r| r.follower_ai != 0 && r.mask & mask != 0 && !self.conditions(r.id, target).0.is_empty())
            .map(|r| r.id)
            .collect()
    }

    /// 0x007AEB50: each condition (137) of the base the follower AI may use, on Self only those ShowOnSelf is 1 of; a
    /// per-follower one once for each member of the party but the hero, with its id, the others with -1.
    pub fn conditions(&self, base: i32, target: i32) -> (Vec<i32>, Vec<i32>) {
        let (mut list, mut ids) = (Vec::new(), Vec::new());
        for r in &self.tables.conditions {
            if r.follower_ai == 0 || r.base != base || (target == 1 && !r.show_on_self) {
                continue;
            }
            if !r.per_follower {
                list.push(r.id);
                ids.push(-1);
            } else {
                for m in self.party().filter(|m| *m != self.hero) {
                    list.push(r.id);
                    ids.push(m as i32);
                }
            }
        }
        (list, ids)
    }

    /// 0x007AFE80: each command type (141) the follower AI may use, valid for the target's type; one that uses something
    /// only if there is something: UseType 4 an ability (0x007AED50) or with UseItem an item (0x007AF6C0), 2 a mode
    /// (0x007AEF50); any other UseType but 0 never.
    pub fn actions(&self, creature: u32, target: i32, base: i32) -> Vec<i32> {
        let mask = self.tables.target_type(target);
        if mask == 0 {
            return Vec::new();
        }
        self.tables
            .commands
            .iter()
            .filter(|r| r.follower_ai != 0 && r.mask & mask != 0)
            .filter(|r| match r.use_type {
                0 => true,
                // UseItem set (the jump at 0x007AFFC4): ListItems (0x007AF6C0) over the party's items decides.
                4 if r.use_item => !self.items(target).is_empty(),
                4 => !self.abilities(creature, target, base).is_empty(),
                2 => !self.modal_abilities(creature).is_empty(),
                _ => false,
            })
            .map(|r| r.id)
            .collect()
    }

    /// `GuiFSCommand::ListTacticActions` 0x00714E20, "<creature> <target> <base>": the command types `ListCommands`
    /// (0x007AFE80, [`Self::actions`]) offers, the ids the movie gets as `_root.fsc_retval`'s int array (0x00714F42),
    /// an empty list as an empty array. The three are read in turn from one wide stringstream, the creature as an
    /// unsigned int (0x00714EA7, [`crate::game::combat::read_unsigned`]), the target and base as ints (0x00714EBD, 0x00714ED3,
    /// [`crate::game::combat::read_int`]); one that finds no number keeps its preset and the stream reads nothing more: the creature
    /// [`LIST_TACTIC_ACTIONS_NO_CREATURE`], the target and base 0 (0x00714EB5, 0x00714ECB).
    pub fn list_tactic_actions(&self, args: &str) -> Vec<i32> {
        let mut rest = args;
        let mut creature = LIST_TACTIC_ACTIONS_NO_CREATURE;
        let (mut target, mut base) = (0, 0);
        if let Some(c) = crate::game::combat::read_unsigned(&mut rest) {
            creature = c;
            if let Some(t) = crate::game::combat::read_int(&mut rest) {
                target = t;
                if let Some(b) = crate::game::combat::read_int(&mut rest) {
                    base = b;
                }
            }
        }
        self.actions(creature, target, base)
    }

    /// 0x007AED50: the creature's abilities whose UseType is 4 and ShowInTactics is set; with a base condition whose
    /// FilterAOE is set, only those with an AOE_Type. (The exe's target test, 0x007AEEBD, tests the target type's mask,
    /// 1, 2 or 4, against 7, which every target passes, so an ability's TargetType is not compared: read so in the
    /// disassembly, and seen in play, 2026-10-23: the game offers Alistair Shield Bash, an enemy's ability, for a Self
    /// row's Health condition, the same six abilities as here.)
    pub fn abilities(&self, creature: u32, _target: i32, base: i32) -> Vec<i32> {
        let filter = base != 0
            && self
                .tables
                .bases
                .iter()
                .find(|r| r.id == base)
                .is_some_and(|r| r.filter_aoe != 0);
        self.abilities_of(creature)
            .into_iter()
            .filter(|&a| {
                let (use_type, _, aoe, show, _) = (self.ability)(a);
                use_type == 4 && show != 0 && (!filter || aoe != 0)
            })
            .collect()
    }

    /// `GuiFSCommand::ListTacticAbilities` 0x00714FD0, "<creature> <target> <base>": the abilities `ListAbilities`
    /// (0x007AED50, [`Self::abilities`]) offers, the ids the movie gets as `_root.fsc_retval`'s int array. The three are
    /// read in turn from one wide stringstream, the creature as an unsigned int (0x00715057, [`crate::game::combat::read_unsigned`]),
    /// the others as ints (0x0071506D, 0x00715083, [`crate::game::combat::read_int`]); one that finds no number keeps its preset and
    /// the stream reads nothing more: the creature [`LIST_TACTIC_ABILITIES_NO_CREATURE`], the target and base 0.
    pub fn list_tactic_abilities(&self, args: &str) -> Vec<i32> {
        let mut rest = args;
        let mut creature = LIST_TACTIC_ABILITIES_NO_CREATURE;
        let (mut target, mut base) = (0, 0);
        if let Some(c) = crate::game::combat::read_unsigned(&mut rest) {
            creature = c;
            if let Some(t) = crate::game::combat::read_int(&mut rest) {
                target = t;
                if let Some(b) = crate::game::combat::read_int(&mut rest) {
                    base = b;
                }
            }
        }
        self.abilities(creature, target, base)
    }

    /// `GuiFSCommand::ListTacticModalAbilities` 0x00714D30, "<creature>": the creature `atoi` reads from the whole
    /// argument (0x00714D6E, [`crate::scripting::strings::atol`]: the leading number only, clamped to a long, 0 for none) taken as unsigned,
    /// given to `ListModalAbilities` (0x007AEF50, [`Self::modal_abilities`]); the modes are set as `_root.fsc_retval`'s
    /// int array (0x00714DB6), an empty list as an empty array.
    pub fn list_tactic_modal_abilities(&self, args: &str) -> Vec<i32> {
        self.modal_abilities(crate::scripting::strings::atol(args) as u32)
    }

    /// 0x007AEF50: the creature's abilities whose UseType is 2 (a mode) and ShowInTactics is set.
    pub fn modal_abilities(&self, creature: u32) -> Vec<i32> {
        self.abilities_of(creature)
            .into_iter()
            .filter(|&a| {
                let (use_type, _, _, show, _) = (self.ability)(a);
                use_type == 2 && show != 0
            })
            .collect()
    }

    /// 0x007AF6C0: the party's items, in the inventory's order, whose ability (none skips the item) shows in tactics and has
    /// the target type's bit in its TargetType (0x007AC000: Self 1, Enemy 4, any other 2). The ids are the items' (+0x4).
    pub fn items(&self, target: i32) -> Vec<i32> {
        let bit = ability_target_bit(target);
        self.party_items
            .iter()
            .filter(|&&(_, ability)| {
                ability != 0 && {
                    let (_, target_type, _, show, _) = (self.ability)(ability);
                    show != 0 && target_type & bit != 0
                }
            })
            .map(|&(id, _)| id as i32)
            .collect()
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040), as ValidateAction (0x007B0170) asks it: the command is among the actions;
    /// else Use Ability (0x007B00B0) with its param among the abilities, or Use Item (0x007B00F4) with an item given
    /// (`item` is not -1, 0x007B00FE) and its param (not the item: 0x007B012B pushes arg 5) among the items' ids.
    pub fn valid(&self, creature: u32, t: &Tactic, item: i32) -> bool {
        use crate::game::combat::tactics::{TACTIC_USE_ABILITY, TACTIC_USE_ITEM};
        let base = self
            .tables
            .conditions
            .iter()
            .find(|r| r.id == t.condition)
            .map_or(0, |r| r.base);
        if self.actions(creature, t.target_type, base).contains(&t.command) {
            return true;
        }
        match t.command {
            TACTIC_USE_ABILITY => self.abilities(creature, t.target_type, base).contains(&t.param),
            TACTIC_USE_ITEM if item != NO_ITEM => self.items(t.target_type).contains(&t.param),
            _ => false,
        }
    }
}

/// The value of a list token as the movie observes it (`GUI.SelectedChar.Tactics.TacticsList`): its rows in one string,
/// so a change of any row or of the creature tells the observer.
/// INFERRED: the movie's observer only rebuilds the list on the attribute's change notice (slot 0x24, 0x007AE4E7) and reads no part of the value.
pub fn digest(id: u32, t: &TacticsData) -> String {
    let mut s = format!("{id}:{}", t.entries.len());
    for e in &t.entries {
        s += &format!(
            ";{}{},{},{},{},{:?},{:?},{},{}",
            u8::from(e.enabled),
            e.target_type,
            e.condition,
            e.command,
            e.param,
            e.target_object,
            e.condition_object,
            e.command_item,
            e.item_tag
        );
    }
    s
}

/// An object id as a row's TargetID or ConditionID gives it: -1 for none.
pub fn object(o: Option<u32>) -> String {
    o.map_or_else(|| "-1".into(), |o| o.to_string())
}

/// A path below `GUI.SelectedChar.Tactics`, for the creature `id`; `shown` gives a row's `ItemName` (true) or `ItemIcon`.
pub fn get(id: u32, t: &TacticsData, rest: &[&str], shown: &dyn Fn(&Tactic, bool) -> String) -> Option<String> {
    Some(match rest {
        [] => digest(id, t),
        ["Enabled"] => u8::from(t.enabled).to_string(),
        ["Dirty"] => u8::from(t.dirty).to_string(),
        ["PresetType"] => t.preset_type.to_string(),
        ["PresetIndex"] => t.preset_index.to_string(),
        ["NumCustomSlots"] => t.custom.len().to_string(),
        ["PresetIdList"] => t.presets.len().to_string(),
        ["PresetIdList", n] => t.presets.get(n.parse::<usize>().ok()?)?.to_string(),
        ["TacticsList"] => digest(id, t),
        ["TacticsList", n, field] => {
            let e = t.entries.get(n.parse::<usize>().ok()?)?;
            match *field {
                "Enabled" => u8::from(e.enabled).to_string(),
                "Target" => e.target_type.to_string(),
                "TargetID" => object(e.target_object),
                "Condition" => e.condition.to_string(),
                "ConditionID" => object(e.condition_object),
                "Command" => e.command.to_string(),
                "CommandParam" => e.param.to_string(),
                // The item's object id, -1 for none (the attribute's 0xFFFFFFFF; its text as the movie reads it is [I]).
                "CommandItem" => object((e.command_item != OBJECT_INVALID).then_some(e.command_item)),
                "ItemName" | "ItemIcon" => shown(e, *field == "ItemName"),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// How many members a list of the screen has (`GetNumMembers`), none for another path.
pub fn count(t: Option<&TacticsData>, path: &str) -> Option<usize> {
    let rest = path.strip_prefix(TOKEN)?.strip_prefix('.')?;
    match rest {
        "TacticsList" => Some(t.map_or(0, |t| t.entries.len())),
        "PresetIdList" => Some(t.map_or(0, |t| t.presets.len())),
        _ => None,
    }
}

/// The movie's `SetValue` of a path below `GUI.SelectedChar.Tactics`: written into the rows at once, as the engine's
/// SmartData attributes are (no engine code between, PARTY.md). True where the path was one of them.
pub fn set(t: &mut TacticsData, rest: &[&str], value: &str) -> bool {
    let int = || value.trim().parse::<f64>().map_or(0, |v| v as i32);
    let id = || {
        value
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| *v >= 0.0 && *v != f64::from(i32::MAX))
            .map(|v| v as u32)
    };
    match rest {
        ["Enabled"] => t.enabled = int() != 0,
        ["TacticsList", n, field] => {
            let Some(e) = n.parse::<usize>().ok().and_then(|n| t.entries.get_mut(n)) else {
                return true;
            };
            match *field {
                "Enabled" => e.enabled = int() != 0,
                "Target" => e.target_type = int(),
                "TargetID" => e.target_object = id(),
                "Condition" => e.condition = int(),
                "ConditionID" => e.condition_object = id(),
                "Command" => e.command = int(),
                "CommandParam" => e.param = int(),
                // An item's object id, or "" for none (Tactics.as PickAction): +0xC8; the refresh follows (RefreshList).
                "CommandItem" => e.command_item = id().unwrap_or(OBJECT_INVALID),
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}

/// The preset copy (0x007AE160): Command, CommandParam, Condition, ConditionID, Enabled, Target and TargetID, as raw
/// words with no notification; a row's item (`command_item`, its tag and resref) is left as it was.
pub fn copy_preset_fields(from: &Tactic, to: &mut Tactic) {
    to.command = from.command;
    to.param = from.param;
    to.condition = from.condition;
    to.condition_object = from.condition_object;
    to.enabled = from.enabled;
    to.target_type = from.target_type;
    to.target_object = from.target_object;
}

/// `DirtyPreset` (0x007AD100).
pub fn mark_dirty(t: &mut TacticsData) {
    t.dirty = true;
}

/// `ValidateAction`'s refusal (0x007B0170): the row's Command 0, CommandParam 0 and CommandItem -1 (the item's strings are not
/// written: the next refresh clears them).
pub fn refuse_row(e: &mut Tactic) {
    e.command = 0;
    e.param = 0;
    e.command_item = OBJECT_INVALID;
}

/// `PartyTactics::HandleMessage_ValidateActionMessage` (0x007B0170), `ValidateAction <row>`: the creature's row `row`
/// checked by `IsCommandValid` (0x007B02C5, [`Lists::valid`]). The check gets the row's Target, its Condition's base,
/// Command and CommandParam, and its CommandItem (+0xC8, read at 0x007B027B) as the item, -1 for none. A refused row gets
/// Command 0, CommandParam 0 and CommandItem -1 ([`refuse_row`]). Only that row is read or written; a row past the end
/// is left alone.
pub fn handle_message_validate_action_message(lists: &Lists, creature: u32, rows: &mut [Tactic], row: usize) {
    let Some(e) = rows.get_mut(row) else { return };
    let item = if e.command_item == OBJECT_INVALID {
        NO_ITEM
    } else {
        e.command_item as i32
    };
    if !lists.valid(creature, e, item) {
        refuse_row(e);
    }
}

/// `PartyTactics::CopyEntryValues` (0x007AE160): the fields of each row, only where the two lists are of one length (0x007AE160:
/// it never resizes); true where it copied.
pub fn copy_entry_values(from: &[Tactic], to: &mut [Tactic]) -> bool {
    if from.len() != to.len() {
        return false;
    }
    for (to, from) in to.iter_mut().zip(from) {
        copy_preset_fields(from, to);
    }
    true
}

/// `SavePreset <slot>` (0x007AE780): the rows copied into the custom slot (`CopyEntryValues`, so only where the slot's rows are
/// as many as the list's, 0x007AE7E2), which becomes the preset; a slot outside the custom ones changes nothing.
pub fn save_preset(t: &mut TacticsData, slot: usize) {
    if slot < t.custom.len() {
        copy_entry_values(&t.entries, &mut t.custom[slot]);
        t.preset_index = slot as u8;
        t.preset_type = 1;
        t.dirty = false;
    }
}

/// `LoadPreset`'s message type 1 (0x007AE59E): a custom slot.
pub const LOAD_PRESET_CUSTOM: i32 = 1;
/// `LoadPreset`'s message type 2 (0x007AE4D7): a script's predefined preset.
pub const LOAD_PRESET_SCRIPT: i32 = 2;
/// The tutorial event `LoadPreset` sends on a loaded preset (`TutorialControl::SendEvent(0x430, 0)`: the call at 0x007AE581 for a
/// script's, 0x007AE681 for a custom slot's, behind the gates at 0x007AE563 and 0x007AE663).
pub const TRAINING_PRESET_LOADED: i32 = 0x430;

/// What `LoadPreset` (0x007AE4B0) left for its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadedPreset {
    /// Nothing more (Off, or no preset at that index).
    Nothing,
    /// A script's preset id, for `ForScript_SetTacticPresetID` (0x007ADB40, the call at 0x007AE53D); the tutorial event follows it.
    Script(i32),
    /// A custom slot's rows were taken; the tutorial event follows.
    Custom,
}

/// `LoadPreset <index> <type>` (0x007AE4B0): Dirty 0; type 2 a script's preset: Enabled 1 (0x007AE4DD), and the id at
/// `PresetIdList[index]` where it is in range and nonzero (0x007AE519, 0x007AE530); type 1 a custom slot: Enabled 1 (0x007AE5A9)
/// before the index is tested, then where it is in range the slot's rows over the list's (`CopyEntryValues`, only for equal
/// lengths, 0x007AE5F6), PresetIndex the index and PresetType 1; any other type is Off (the branch at 0x007AE59E): disabled,
/// no preset, every row reset (0x007ABEC0) and then its Enabled 0 (the call at 0x007AE750).
pub fn load_preset(t: &mut TacticsData, index: i32, kind: i32) -> LoadedPreset {
    t.dirty = false;
    let slot = usize::try_from(index).ok();
    match kind {
        LOAD_PRESET_SCRIPT => {
            t.enabled = true;
            match slot.and_then(|i| t.presets.get(i)) {
                Some(&id) if id != 0 => LoadedPreset::Script(id),
                _ => LoadedPreset::Nothing,
            }
        }
        LOAD_PRESET_CUSTOM => {
            t.enabled = true;
            let Some(i) = slot.filter(|i| *i < t.custom.len()) else {
                return LoadedPreset::Nothing;
            };
            copy_entry_values(&t.custom[i], &mut t.entries);
            t.preset_index = i as u8;
            t.preset_type = 1;
            LoadedPreset::Custom
        }
        _ => {
            t.enabled = false;
            t.preset_index = 0;
            t.preset_type = 0;
            for e in &mut t.entries {
                e.reset();
                e.enabled = false;
            }
            LoadedPreset::Nothing
        }
    }
}

/// `GuiFSCommand::GetObjectNameByID` 0x007160B0, a movie's "<id>": the id read from a wide stringstream as an unsigned int
/// ([`crate::game::combat::read_unsigned`], 0x00716160), left its preset [`crate::scripting::value::OBJECT_INVALID`] (0xFFFFFFFF stored at 0x00716158)
/// where the stream gives none; the object of that id (`CClientExoApp::GetObjectById` 0x005D5BE0) answers the text of its
/// name attribute (+0xD4, `LocString::GetText` 0x004D1EB0), no object the empty string (0x00716175, 0x00716192), the movie
/// getting it as a string (type 5, 0x007161D2).
/// The host gives the `names` of the objects the screen can ask about (the pool's and those its rows name); an id not among
/// them is blank.
pub fn gui_fs_command_get_object_name_by_id(names: &[(u32, String)], args: &str) -> String {
    let id = crate::game::combat::read_unsigned(&mut { args }).unwrap_or(crate::scripting::value::OBJECT_INVALID);
    names
        .iter()
        .find(|(m, _)| *m == id)
        .map_or_else(String::new, |(_, name)| name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object_names() -> Vec<(u32, String)> {
        vec![(12, "Alistair".to_owned()), (40, "Morrigan".to_owned())]
    }

    #[test]
    fn get_object_name_by_id_0x007160b0_answers_the_objects_name() {
        assert_eq!(gui_fs_command_get_object_name_by_id(&object_names(), "40"), "Morrigan");
        assert_eq!(gui_fs_command_get_object_name_by_id(&object_names(), "12"), "Alistair");
    }

    #[test]
    fn get_object_name_by_id_0x007160b0_answers_blank_for_no_object() {
        assert_eq!(gui_fs_command_get_object_name_by_id(&object_names(), "13"), "");
    }

    #[test]
    fn get_object_name_by_id_0x007160b0_reads_the_id_as_a_streams_unsigned_int() {
        let names = object_names();
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "  12 abc"), "Alistair");
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "12.5"), "Alistair");
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "+40"), "Morrigan");
    }

    #[test]
    fn get_object_name_by_id_0x007160b0_with_no_number_asks_for_the_preset_no_object() {
        let mut names = object_names();
        names.push((0, "Zero".to_owned()));
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, ""), "");
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "abc"), "");
        // The preset is the id asked for: an object of that id would be named.
        names.push((crate::scripting::value::OBJECT_INVALID, "Preset".to_owned()));
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "abc"), "Preset");
    }

    #[test]
    fn get_object_name_by_id_0x007160b0_wraps_a_negative_id() {
        let mut names = object_names();
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "-1"), "");
        names.push((u32::MAX, "Wrapped".to_owned()));
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "-1"), "Wrapped");
        names.push((u32::MAX - 39, "Forty".to_owned()));
        assert_eq!(gui_fs_command_get_object_name_by_id(&names, "-40"), "Forty");
    }

    fn data() -> TacticsData {
        TacticsData {
            enabled: true,
            preset_type: 1,
            entries: vec![
                Tactic {
                    enabled: true,
                    target_type: 3,
                    condition: 5,
                    command: 2,
                    ..Tactic::default()
                },
                Tactic::default(),
            ],
            presets: vec![2001, 2004],
            custom: vec![vec![Tactic::default(); 2]; 3],
            ..TacticsData::default()
        }
    }

    fn read(id: u32, t: &TacticsData, rest: &[&str]) -> Option<String> {
        get(id, t, rest, &|_, _| String::new())
    }

    #[test]
    fn the_movie_reads_and_writes_the_rows() {
        let mut t = data();
        assert_eq!(read(7, &t, &["TacticsList", "0", "Target"]).as_deref(), Some("3"));
        assert_eq!(read(7, &t, &["TacticsList", "0", "TargetID"]).as_deref(), Some("-1"));
        // A new row is on: PartyTacticEntry's ctor (0x007AD310) writes Enabled 1 last.
        assert_eq!(read(7, &t, &["TacticsList", "1", "Enabled"]).as_deref(), Some("1"));
        assert_eq!(read(7, &t, &["PresetIdList", "1"]).as_deref(), Some("2004"));
        assert_eq!(read(7, &t, &["NumCustomSlots"]).as_deref(), Some("3"));
        assert_eq!(read(7, &t, &["TacticsList", "2", "Target"]), None);
        assert_eq!(count(Some(&t), "GUI.SelectedChar.Tactics.TacticsList"), Some(2));
        assert_eq!(count(Some(&t), "GUI.SelectedChar.Tactics.PresetIdList"), Some(2));
        assert_eq!(count(None, "GUI.SelectedChar.Tactics.TacticsList"), Some(0));
        assert_eq!(count(Some(&t), "Party.Members"), None);
        let before = read(7, &t, &["TacticsList"]);
        assert!(set(&mut t, &["TacticsList", "1", "Condition"], "12"));
        assert!(set(&mut t, &["TacticsList", "1", "TargetID"], "-1"));
        assert!(set(&mut t, &["TacticsList", "1", "ConditionID"], "2147483647"));
        assert!(set(&mut t, &["TacticsList", "1", "Enabled"], "1"));
        assert!(set(&mut t, &["Enabled"], "0"));
        assert!(!set(&mut t, &["Dirty"], "1"));
        assert_eq!(t.entries[1].condition, 12);
        assert!(t.entries[1].enabled && !t.enabled);
        assert_eq!(t.entries[1].condition_object, None);
        assert_ne!(read(7, &t, &["TacticsList"]), before);
    }

    #[test]
    fn presets_save_and_load_and_a_dirty_mark() {
        let mut d = data();
        save_preset(&mut d, 2);
        assert_eq!(d.custom[2], d.entries);
        assert_eq!((d.preset_type, d.preset_index, d.dirty), (1, 2, false));
        mark_dirty(&mut d);
        assert!(d.dirty);
        load_preset(&mut d, 0, 0);
        assert!(!d.enabled && !d.dirty && d.preset_type == 0);
        assert!(d.entries.iter().all(|e| !e.enabled && e.command == 0));
        load_preset(&mut d, 2, 1);
        assert!(d.enabled);
        assert_eq!(d.entries[0].command, 2);
        // A slot past the custom ones changes nothing.
        let before = d.clone();
        save_preset(&mut d, 9);
        assert_eq!(d, before);
        let mut row = d.entries[0].clone();
        refuse_row(&mut row);
        assert_eq!((row.command, row.param, row.command_item), (0, 0, OBJECT_INVALID));
    }

    /// `HandleMessage_DirtyPresetMessage` (0x007AD100) writes 1 into the Dirty attribute (+0xE4) at 0x007AD10E,
    /// whether it was clear or already set.
    #[test]
    fn party_tactics_handle_message_dirty_preset_message_sets_dirty_whatever_it_was() {
        for before in [false, true] {
            let mut t = TacticsData {
                dirty: before,
                ..data()
            };
            mark_dirty(&mut t);
            assert!(t.dirty, "dirty before {before}");
        }
    }

    /// 0x007AD100 writes only the Dirty attribute: Enabled, the preset's type, index and ids, the custom slots and every
    /// row stay as they were.
    #[test]
    fn party_tactics_handle_message_dirty_preset_message_changes_nothing_but_dirty() {
        let mut t = TacticsData {
            preset_index: 2,
            ..data()
        };
        let before = t.clone();
        mark_dirty(&mut t);
        assert_eq!(t, TacticsData { dirty: true, ..before });
    }

    use crate::game::combat::abilities::{ITEM, SKILL, SPELL, TALENT};

    /// The creature whose abilities `PartyTactics::ListAbilities` (0x007AED50) walks.
    const CREATURE: u32 = 20;
    /// A base condition (139) with FilterAOE set, and one with it 0.
    const FILTERING_BASE: i32 = 10;
    const PLAIN_BASE: i32 = 11;

    /// abi_base's (UseType, TargetType, AOE_Type, ShowInTactics, AbilityType) of the fixture's abilities; any other has no
    /// row, every column read 0.
    fn ability_columns(a: i32) -> AbilityColumns {
        match a {
            1 => (4, 1, 0, 1, TALENT),
            2 => (4, 4, 1, 1, SPELL),
            3 => (4, 2, 0, 1, SKILL),
            4 => (4, 7, 1, 1, ITEM),
            5 => (2, 7, 1, 1, TALENT),
            6 => (4, 7, 1, 0, TALENT),
            7 => (3, 7, 1, 1, TALENT),
            8 => (4, 0, 1, 1, TALENT),
            _ => (0, 0, 0, 0, 0),
        }
    }

    fn tables() -> Tables {
        Tables {
            bases: vec![
                Row {
                    id: FILTERING_BASE,
                    filter_aoe: 1,
                    ..Row::default()
                },
                Row {
                    id: PLAIN_BASE,
                    filter_aoe: 0,
                    ..Row::default()
                },
            ],
            ..Tables::default()
        }
    }

    fn member(given: &[i32]) -> Member {
        let mut m = Member {
            id: CREATURE,
            ..Member::default()
        };
        m.abilities.extend(given);
        m
    }

    fn list(members: &[Member], target: i32, base: i32) -> Vec<i32> {
        let tables = tables();
        let ability = |a| ability_columns(a);
        let lists = Lists {
            ability: &ability,
            tables: &tables,
            members,
            pool: &[],
            hero: 0,
            party_items: &[],
        };
        lists.abilities(CREATURE, target, base)
    }

    /// `ListTacticAbilities` 0x00714FD0 over the fixture's tables and these members, given its argument.
    fn list_tactic_abilities(members: &[Member], args: &str) -> Vec<i32> {
        let tables = tables();
        let ability = |a| ability_columns(a);
        Lists {
            ability: &ability,
            tables: &tables,
            members,
            pool: &[],
            hero: 0,
            party_items: &[],
        }
        .list_tactic_abilities(args)
    }

    /// 0x00714FD0 reads "<creature> <target> <base>" in turn from one stream: blanks skipped before each, a sign and
    /// decimal digits up to the first other character.
    #[test]
    fn list_tactic_abilities_reads_creature_target_and_base_in_turn() {
        let members = [member(&[1, 2, 3])];
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 1 {FILTERING_BASE}")),
            [2]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("  {CREATURE}\t1   {FILTERING_BASE}")),
            [2]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("+{CREATURE} -1 +{FILTERING_BASE}junk")),
            [2]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 1 {PLAIN_BASE}")),
            [1, 2, 3]
        );
    }

    /// 0x00714FD0: a value whose read finds no number keeps its preset, the creature 0xFFFFFFFF (0x0071504F), the target
    /// and base 0.
    #[test]
    fn list_tactic_abilities_keeps_the_presets_without_numbers() {
        let preset = Member {
            id: LIST_TACTIC_ABILITIES_NO_CREATURE,
            ..member(&[1, 2, 3])
        };
        assert_eq!(list_tactic_abilities(std::slice::from_ref(&preset), ""), [1, 2, 3]);
        assert_eq!(list_tactic_abilities(&[preset], "x"), [1, 2, 3]);
        assert!(list_tactic_abilities(&[member(&[1, 2, 3])], "").is_empty());
        assert_eq!(
            list_tactic_abilities(&[member(&[1, 2, 3])], &CREATURE.to_string()),
            [1, 2, 3]
        );
    }

    /// 0x00714FD0: after a failed read the stream reads nothing more; a number that follows is not taken.
    #[test]
    fn list_tactic_abilities_reads_nothing_after_a_failure() {
        let members = [member(&[1, 2, 3])];
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} x {FILTERING_BASE}")),
            [1, 2, 3]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 1.5 {FILTERING_BASE}")),
            [1, 2, 3]
        );
        assert!(list_tactic_abilities(&members, &format!("x {CREATURE} 1 {FILTERING_BASE}")).is_empty());
    }

    /// 0x00714FD0: an int read past the int range fails (0x004110F0), not wrapped; the unsigned creature read negates a
    /// minus modulo 2^32 (0x00454190) and fails past the unsigned range.
    #[test]
    fn list_tactic_abilities_fails_ints_past_their_range_and_wraps_a_negative_creature() {
        let members = [member(&[1, 2, 3])];
        // 2^32 + 10 would wrap to the filtering base.
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 1 4294967306")),
            [1, 2, 3]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 4294967297 {FILTERING_BASE}")),
            [1, 2, 3]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} -2147483649 {FILTERING_BASE}")),
            [1, 2, 3]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} -2147483648 {FILTERING_BASE}")),
            [2]
        );
        assert_eq!(
            list_tactic_abilities(
                &members,
                &format!("-{} 1 {FILTERING_BASE}", (1u64 << 32) - u64::from(CREATURE))
            ),
            [2]
        );
        let preset = Member {
            id: LIST_TACTIC_ABILITIES_NO_CREATURE,
            ..member(&[1, 2, 3])
        };
        assert_eq!(list_tactic_abilities(std::slice::from_ref(&preset), "-1"), [1, 2, 3]);
        assert_eq!(
            list_tactic_abilities(&[preset], &format!("4294967296 1 {FILTERING_BASE}")),
            [1, 2, 3]
        );
    }

    /// 0x00714FD0 gives `ListAbilities` (0x007150AF) the creature, target and base in that order, and answers every id it
    /// lists in its order (talents, spells, skills).
    #[test]
    fn list_tactic_abilities_answers_list_abilities_in_order() {
        let members = [member(&[3, 2, 1])];
        assert_eq!(list_tactic_abilities(&members, &format!("{CREATURE} 1 0")), [1, 2, 3]);
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} {FILTERING_BASE} 1")),
            [1, 2, 3]
        );
        assert_eq!(
            list_tactic_abilities(&members, &format!("{CREATURE} 1 {FILTERING_BASE}")),
            [2]
        );
    }

    /// 0x00714FD0 with nothing listed still answers an empty array (count 0, 0x007150DA).
    #[test]
    fn list_tactic_abilities_answers_empty_when_nothing_is_listed() {
        assert_eq!(
            list_tactic_abilities(&[], &format!("{CREATURE} 1 0")),
            Vec::<i32>::new()
        );
        assert_eq!(
            list_tactic_abilities(&[member(&[1, 3])], &format!("{CREATURE} 1 {FILTERING_BASE}")),
            Vec::<i32>::new()
        );
    }

    /// Fixture command types (141), in row order: a mode command (UseType 2), one used everywhere (UseType 0), an ability
    /// command (UseType 4), one valid only for target bit 2, one of UseType 3 (never offered), one not for the AI.
    const MODE_COMMAND: i32 = 30;
    const ALWAYS_COMMAND: i32 = 10;
    const ABILITY_COMMAND: i32 = 20;
    const OTHER_ONLY_COMMAND: i32 = 40;
    const NEVER_COMMAND: i32 = 50;
    const NOT_AI_COMMAND: i32 = 60;
    /// Fixture target types (140): 0 with mask 2 (so the preset target is seen), 1 with mask 1, 2 with mask 2, and 3 with
    /// mask 8, which no command is valid for.
    const NO_COMMAND_TARGET: i32 = 3;

    /// The fixture's tables with target and command types; the creature's ability 1 (UseType 4, no AOE) offers the
    /// ability command except under the filtering base, its ability 5 (UseType 2) the mode command.
    fn action_tables() -> Tables {
        let mut t = tables();
        t.targets = [(0, 2), (1, 1), (2, 2), (NO_COMMAND_TARGET, 8)]
            .into_iter()
            .map(|(id, mask)| Row {
                id,
                mask,
                ..Row::default()
            })
            .collect();
        t.commands = [
            (MODE_COMMAND, 1, 7, 2),
            (ALWAYS_COMMAND, 1, 7, 0),
            (ABILITY_COMMAND, 1, 7, 4),
            (OTHER_ONLY_COMMAND, 1, 2, 0),
            (NEVER_COMMAND, 1, 7, 3),
            (NOT_AI_COMMAND, 0, 7, 0),
        ]
        .into_iter()
        .map(|(id, follower_ai, mask, use_type)| Row {
            id,
            follower_ai,
            mask,
            use_type,
            ..Row::default()
        })
        .collect();
        t
    }

    /// `ListTacticActions` 0x00714E20 over the action tables and these members, given its argument.
    fn list_tactic_actions(members: &[Member], args: &str) -> Vec<i32> {
        let tables = action_tables();
        let ability = |a| ability_columns(a);
        Lists {
            ability: &ability,
            tables: &tables,
            members,
            pool: &[],
            hero: 0,
            party_items: &[],
        }
        .list_tactic_actions(args)
    }

    /// The creature with an ability command's ability (1) and a mode (5).
    fn acting() -> [Member; 1] {
        [member(&[1, 5])]
    }

    /// 0x00714E20 reads "<creature> <target> <base>" in turn from one stream: blanks skipped before each, a sign and
    /// decimal digits up to the first other character.
    #[test]
    fn list_tactic_actions_reads_creature_target_and_base_in_turn() {
        let all = [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND, OTHER_ONLY_COMMAND];
        let filtered = [MODE_COMMAND, ALWAYS_COMMAND, OTHER_ONLY_COMMAND];
        assert_eq!(list_tactic_actions(&acting(), &format!("{CREATURE} 2 0")), all);
        assert_eq!(list_tactic_actions(&acting(), &format!("  {CREATURE}\t2   0")), all);
        assert_eq!(
            list_tactic_actions(&acting(), &format!("+{CREATURE} +2 +{FILTERING_BASE}junk")),
            filtered
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 2 {FILTERING_BASE}")),
            filtered
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 1 0")),
            [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND]
        );
    }

    /// 0x00714E20: a value whose read finds no number keeps its preset, the creature 0xFFFFFFFF (0x00714E9F), the target
    /// (0x00714EB5) and base (0x00714ECB) 0.
    #[test]
    fn list_tactic_actions_keeps_the_presets_without_numbers() {
        let all = [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND, OTHER_ONLY_COMMAND];
        let preset = Member {
            id: LIST_TACTIC_ACTIONS_NO_CREATURE,
            ..member(&[1, 5])
        };
        assert_eq!(list_tactic_actions(std::slice::from_ref(&preset), ""), all);
        assert_eq!(list_tactic_actions(std::slice::from_ref(&preset), "x"), all);
        assert_eq!(list_tactic_actions(&acting(), ""), [ALWAYS_COMMAND, OTHER_ONLY_COMMAND]);
        assert_eq!(list_tactic_actions(&acting(), &CREATURE.to_string()), all);
        assert_eq!(list_tactic_actions(&acting(), &format!("{CREATURE} 2")), all);
    }

    /// 0x00714E20: after a failed read the stream reads nothing more; a number that follows is not taken.
    #[test]
    fn list_tactic_actions_reads_nothing_after_a_failure() {
        let all = [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND, OTHER_ONLY_COMMAND];
        // Target 1 would drop the target-2-only command; the filtering base the ability command.
        assert_eq!(list_tactic_actions(&acting(), &format!("{CREATURE} x 1")), all);
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 2.5 {FILTERING_BASE}")),
            all
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("x {CREATURE} 2 0")),
            [ALWAYS_COMMAND, OTHER_ONLY_COMMAND]
        );
    }

    /// 0x00714E20: an int read past the int range fails (0x004110F0), not wrapped; the unsigned creature read negates a
    /// minus modulo 2^32 (0x00454190) and fails past the unsigned range.
    #[test]
    fn list_tactic_actions_fails_ints_past_their_range_and_wraps_a_negative_creature() {
        let all = [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND, OTHER_ONLY_COMMAND];
        let on_self = [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND];
        // 2^32 + 1 would wrap to target 1.
        assert_eq!(list_tactic_actions(&acting(), &format!("{CREATURE} 4294967297 0")), all);
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} -2147483649 0")),
            all
        );
        // 2^32 + 10 would wrap to the filtering base.
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 1 4294967306")),
            on_self
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 1 -2147483648")),
            on_self
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("-{} 1 0", (1u64 << 32) - u64::from(CREATURE))),
            on_self
        );
        let preset = Member {
            id: LIST_TACTIC_ACTIONS_NO_CREATURE,
            ..member(&[1, 5])
        };
        assert_eq!(list_tactic_actions(std::slice::from_ref(&preset), "-1 1 0"), on_self);
        // Past an unsigned int: the creature and target keep their presets (target 0, mask 2), not creature 0, target 1.
        assert_eq!(list_tactic_actions(&[preset], "4294967296 1 0"), all);
    }

    /// 0x00714E20 gives `ListCommands` (0x00714EFF) the creature, target and base in that order, and answers every id it
    /// lists in the command table's row order.
    #[test]
    fn list_tactic_actions_answers_list_commands_in_order() {
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 1 {FILTERING_BASE}")),
            [MODE_COMMAND, ALWAYS_COMMAND]
        );
        // The base where the target goes: no such target type.
        assert!(list_tactic_actions(&acting(), &format!("{CREATURE} {FILTERING_BASE} 1")).is_empty());
        // Another creature: no ability or mode, so neither command that uses one.
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{} 1 0", CREATURE + 1)),
            [ALWAYS_COMMAND]
        );
        let only_mode = [member(&[5])];
        assert_eq!(
            list_tactic_actions(&only_mode, &format!("{CREATURE} 1 0")),
            [MODE_COMMAND, ALWAYS_COMMAND]
        );
        let only_ability = [member(&[1])];
        assert_eq!(
            list_tactic_actions(&only_ability, &format!("{CREATURE} 1 0")),
            [ALWAYS_COMMAND, ABILITY_COMMAND]
        );
        let none_listed = [NEVER_COMMAND, NOT_AI_COMMAND];
        assert!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 2 0"))
                .iter()
                .all(|c| !none_listed.contains(c))
        );
    }

    /// 0x00714E20 with nothing listed still answers an empty array (count 0, 0x00714F2A/0x00714F2C).
    #[test]
    fn list_tactic_actions_answers_empty_when_nothing_is_listed() {
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} 9 0")),
            Vec::<i32>::new()
        );
        assert_eq!(
            list_tactic_actions(&acting(), &format!("{CREATURE} {NO_COMMAND_TARGET} 0")),
            Vec::<i32>::new()
        );
    }

    /// `PartyTactics::ListCommands` (0x007AFE80) for [`CREATURE`] over these tables, members and party items, abi_base per
    /// [`ability_columns`].
    fn list_commands(
        tables: &Tables,
        members: &[Member],
        party_items: &[(u32, i32)],
        target: i32,
        base: i32,
    ) -> Vec<i32> {
        let ability = |a| ability_columns(a);
        Lists {
            ability: &ability,
            tables,
            members,
            pool: &[],
            hero: 0,
            party_items,
        }
        .actions(CREATURE, target, base)
    }

    /// Fixture: a Use Item command type (UseType 4 with UseItem) and an ability one (UseType 4 without), both valid for
    /// every target; target types 1 (mask 1) and 2 (mask 2).
    const ITEM_COMMAND: i32 = 70;
    fn item_command_tables() -> Tables {
        let mut t = action_tables();
        t.commands = vec![
            Row {
                id: ITEM_COMMAND,
                follower_ai: 1,
                mask: 7,
                use_type: 4,
                use_item: true,
                ..Row::default()
            },
            Row {
                id: ABILITY_COMMAND,
                follower_ai: 1,
                mask: 7,
                use_type: 4,
                ..Row::default()
            },
        ];
        t
    }

    /// 0x007AFEE4/0x007AFEEF: a target type with no row in 140, or whose Type is 0, gets no command, not even a UseType 0 one.
    #[test]
    fn party_tactics_list_commands_needs_the_target_types_mask() {
        let mut tables = action_tables();
        tables.targets.push(Row {
            id: 8,
            mask: 0,
            ..Row::default()
        });
        assert!(list_commands(&tables, &acting(), &[], 9, 0).is_empty());
        assert!(list_commands(&tables, &acting(), &[], 8, 0).is_empty());
    }

    /// 0x007AFF10 to 0x007B0021: the command rows walked from index 0 up, each kept id in the table's row order, not by id.
    #[test]
    fn party_tactics_list_commands_lists_in_the_tables_row_order() {
        assert_eq!(
            list_commands(&action_tables(), &acting(), &[], 2, 0),
            [MODE_COMMAND, ALWAYS_COMMAND, ABILITY_COMMAND, OTHER_ONLY_COMMAND]
        );
    }

    /// 0x007AFF9A: a command whose FollowerAI is 0 is never listed, though valid for the target and of UseType 0.
    #[test]
    fn party_tactics_list_commands_skips_a_command_not_for_the_follower_ai() {
        for target in [0, 1, 2] {
            assert!(!list_commands(&action_tables(), &acting(), &[], target, 0).contains(&NOT_AI_COMMAND));
        }
    }

    /// 0x007AFFA5: ValidForTarget must share a bit with the target type's Type.
    #[test]
    fn party_tactics_list_commands_needs_valid_for_target_to_share_the_targets_bit() {
        assert!(!list_commands(&action_tables(), &acting(), &[], 1, 0).contains(&OTHER_ONLY_COMMAND));
        assert!(list_commands(&action_tables(), &acting(), &[], 2, 0).contains(&OTHER_ONLY_COMMAND));
        assert!(list_commands(&action_tables(), &acting(), &[], NO_COMMAND_TARGET, 0).is_empty());
    }

    /// 0x007AFFB6: UseType 0 is listed with no list asked, for a creature with no abilities and a party with no items.
    #[test]
    fn party_tactics_list_commands_lists_use_type_0_without_further_test() {
        assert_eq!(list_commands(&action_tables(), &[], &[], 1, 0), [ALWAYS_COMMAND]);
    }

    /// 0x007AFFC4 into 0x007AF6C0: a UseType 4 command with UseItem asks the party's items only; the creature's abilities
    /// do not offer it.
    #[test]
    fn party_tactics_list_commands_use_item_asks_list_items() {
        let tables = item_command_tables();
        let shown_item = [(100, 4)];
        assert_eq!(list_commands(&tables, &[member(&[1])], &[], 1, 0), [ABILITY_COMMAND]);
        assert_eq!(list_commands(&tables, &[], &shown_item, 1, 0), [ITEM_COMMAND]);
        // An item whose ability does not show in tactics (6) offers nothing.
        assert!(list_commands(&tables, &[], &[(100, 6)], 1, 0).is_empty());
    }

    /// 0x007AFFD5 into 0x007AED50: a UseType 4 command without UseItem asks the creature's abilities with the base
    /// condition (its FilterAOE applied); the party's items do not offer it.
    #[test]
    fn party_tactics_list_commands_use_ability_asks_list_abilities_with_the_base() {
        let tables = item_command_tables();
        assert!(!list_commands(&tables, &[], &[(100, 4)], 1, 0).contains(&ABILITY_COMMAND));
        // Ability 1 has no AOE_Type: offered without a filter, not under the filtering base; ability 2 has one.
        assert!(list_commands(&tables, &[member(&[1])], &[], 1, PLAIN_BASE).contains(&ABILITY_COMMAND));
        assert!(!list_commands(&tables, &[member(&[1])], &[], 1, FILTERING_BASE).contains(&ABILITY_COMMAND));
        assert!(list_commands(&tables, &[member(&[2])], &[], 1, FILTERING_BASE).contains(&ABILITY_COMMAND));
    }

    /// 0x007AFFF7 into 0x007AEF50: a UseType 2 command is listed only when the creature has a mode shown in tactics.
    #[test]
    fn party_tactics_list_commands_use_type_2_asks_list_modal_abilities() {
        assert!(list_commands(&action_tables(), &[member(&[5])], &[], 1, 0).contains(&MODE_COMMAND));
        assert!(!list_commands(&action_tables(), &[member(&[1])], &[], 1, 0).contains(&MODE_COMMAND));
    }

    /// 0x007AFFEE: any UseType but 0, 2 and 4 is never listed, whatever the creature and party hold.
    #[test]
    fn party_tactics_list_commands_never_lists_another_use_type() {
        for target in [0, 1, 2] {
            assert!(!list_commands(&action_tables(), &acting(), &[(100, 4)], target, 0).contains(&NEVER_COMMAND));
        }
    }

    /// The existence answer (0x007B000E): `ListTargets` (0x007B0A80) offers a target type only where `ListCommands` with
    /// base 0 lists a command for it.
    #[test]
    fn party_tactics_list_commands_existence_decides_list_targets() {
        let mut tables = item_command_tables();
        for t in &mut tables.targets {
            t.follower_ai = 1;
        }
        let ability = |a| ability_columns(a);
        let targets = |members: &[Member]| {
            Lists {
                ability: &ability,
                tables: &tables,
                members,
                pool: &[],
                hero: 0,
                party_items: &[],
            }
            .targets(CREATURE)
            .0
        };
        // Both commands are valid for masks 1, 2 and 4: targets 0, 1 and 2, never NO_COMMAND_TARGET (mask 8).
        assert_eq!(targets(&[member(&[1])]), [0, 1, 2]);
        assert!(targets(&[member(&[6])]).is_empty(), "no command has anything to use");
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040) of [`CREATURE`]'s row over these tables, members and party items, abi_base
    /// per [`ability_columns`], given `item`.
    fn is_command_valid(
        tables: &Tables,
        members: &[Member],
        party_items: &[(u32, i32)],
        row: &Tactic,
        item: i32,
    ) -> bool {
        let ability = |a| ability_columns(a);
        Lists {
            ability: &ability,
            tables,
            members,
            pool: &[],
            hero: 0,
            party_items,
        }
        .valid(CREATURE, row, item)
    }

    fn tactic(target_type: i32, condition: i32, command: i32, param: i32) -> Tactic {
        Tactic {
            target_type,
            condition,
            command,
            param,
            ..Tactic::default()
        }
    }

    use crate::game::combat::tactics::{TACTIC_USE_ABILITY, TACTIC_USE_ITEM};

    /// 0x007B00A5: a command `ListCommands` offers is valid, its param and item not looked at.
    #[test]
    fn party_tactics_is_command_valid_takes_an_offered_command_whatever_its_param_and_item() {
        let tables = action_tables();
        for item in [-1, 0, 55] {
            assert!(is_command_valid(
                &tables,
                &[],
                &[],
                &tactic(1, 0, ALWAYS_COMMAND, 999),
                item
            ));
        }
        let mut tables = action_tables();
        tables.commands.push(Row {
            id: TACTIC_USE_ABILITY,
            follower_ai: 1,
            mask: 7,
            use_type: 4,
            ..Row::default()
        });
        // Offered (the creature has ability 1): a param it does not have is not compared.
        assert!(is_command_valid(
            &tables,
            &[member(&[1])],
            &[],
            &tactic(1, 0, TACTIC_USE_ABILITY, 999),
            -1
        ));
    }

    /// 0x007B00B0 to 0x007B00E7: Use Ability not offered is valid when its param is among the abilities `ListAbilities`
    /// lists; a mode, one not shown in tactics or one the creature lacks is not.
    #[test]
    fn party_tactics_is_command_valid_falls_back_to_the_ability_list_for_use_ability() {
        let tables = action_tables();
        let members = [member(&[1, 5, 6])];
        let valid = |param| is_command_valid(&tables, &members, &[], &tactic(1, 0, TACTIC_USE_ABILITY, param), -1);
        assert!(valid(1));
        assert!(!valid(5), "a mode");
        assert!(!valid(6), "not shown in tactics");
        assert!(!valid(2), "not the creature's");
    }

    /// 0x007B00CD passes the base on to `ListAbilities`: under a base whose FilterAOE is set, a param with no AOE_Type
    /// is refused and one with an AOE_Type taken.
    #[test]
    fn party_tactics_is_command_valid_applies_the_bases_aoe_filter_to_the_ability_param() {
        /// Fixture: a condition (137) under the filtering base.
        const FILTERED_CONDITION: i32 = 100;
        let mut tables = action_tables();
        tables.conditions.push(Row {
            id: FILTERED_CONDITION,
            base: FILTERING_BASE,
            ..Row::default()
        });
        let members = [member(&[1, 2])];
        let valid = |condition, param| {
            is_command_valid(
                &tables,
                &members,
                &[],
                &tactic(1, condition, TACTIC_USE_ABILITY, param),
                -1,
            )
        };
        assert!(valid(0, 1));
        assert!(!valid(FILTERED_CONDITION, 1), "no AOE_Type");
        assert!(valid(FILTERED_CONDITION, 2));
    }

    /// 0x007B00F4 to 0x007B0138: Use Item not offered, with an item given, is valid when its param, not the item, is among
    /// `ListItems`' ids for the target type.
    #[test]
    fn party_tactics_is_command_valid_falls_back_to_the_item_list_for_use_item() {
        let tables = action_tables();
        let party_items = [(100, 4), (101, 6)];
        let valid =
            |param, item| is_command_valid(&tables, &[], &party_items, &tactic(1, 0, TACTIC_USE_ITEM, param), item);
        assert!(valid(100, 55));
        assert!(!valid(101, 55), "an item whose ability does not show");
        assert!(!valid(55, 100), "the item is not what is tested");
    }

    /// 0x007B00FE: Use Item not offered with the item -1 is refused, even with a listed param.
    #[test]
    fn party_tactics_is_command_valid_refuses_use_item_without_an_item() {
        let tables = action_tables();
        assert!(!is_command_valid(
            &tables,
            &[],
            &[(100, 4)],
            &tactic(1, 0, TACTIC_USE_ITEM, 100),
            -1
        ));
    }

    /// 0x007B00F7: only Use Ability and Use Item have a fallback; any other command not offered is refused, whatever its
    /// param and item.
    #[test]
    fn party_tactics_is_command_valid_refuses_any_other_command_not_offered() {
        let tables = action_tables();
        let members = [member(&[1])];
        let items = [(100, 4)];
        for command in [NEVER_COMMAND, NOT_AI_COMMAND, 99] {
            for param in [1, 100] {
                assert!(
                    !is_command_valid(&tables, &members, &items, &tactic(1, 0, command, param), 100),
                    "command {command} param {param}"
                );
            }
        }
        // Valid only for target bit 2: refused on target 1.
        assert!(!is_command_valid(
            &tables,
            &members,
            &items,
            &tactic(1, 0, OTHER_ONLY_COMMAND, 1),
            100
        ));
    }

    /// `HandleMessage_ValidateActionMessage` (0x007B0170) of `row` among `rows`, [`CREATURE`]'s, over these tables,
    /// members and party items.
    fn validate_action(
        tables: &Tables,
        members: &[Member],
        party_items: &[(u32, i32)],
        rows: &mut [Tactic],
        row: usize,
    ) {
        let ability = |a| ability_columns(a);
        let lists = Lists {
            ability: &ability,
            tables,
            members,
            pool: &[],
            hero: 0,
            party_items,
        };
        handle_message_validate_action_message(&lists, CREATURE, rows, row);
    }

    /// A row with every field set: Target 1, Condition 0, the command and param given, the item 55 with its strings.
    fn full_row(command: i32, param: i32) -> Tactic {
        Tactic {
            enabled: false,
            target_type: 1,
            condition: 0,
            command,
            param,
            target_object: Some(7),
            condition_object: Some(8),
            command_item: 55,
            item_tag: "tag".into(),
            item_resref: "resref".into(),
        }
    }

    /// 0x007B02D0: IsCommandValid true jumps past the writes; an offered command's row stays exactly as it was.
    #[test]
    fn party_tactics_handle_message_validate_action_message_keeps_a_valid_row() {
        let mut rows = [full_row(ALWAYS_COMMAND, 5)];
        let before = rows.clone();
        validate_action(&action_tables(), &[], &[], &mut rows, 0);
        assert_eq!(rows, before);
    }

    /// 0x007B030B, 0x007B0340, 0x007B0375: refused, Command 0, CommandParam 0 and CommandItem -1; Enabled, Target,
    /// TargetID, Condition, ConditionID and the item's strings are not written.
    #[test]
    fn party_tactics_handle_message_validate_action_message_refuses_command_param_and_item() {
        let mut rows = [full_row(NEVER_COMMAND, 5)];
        let before = rows[0].clone();
        validate_action(&action_tables(), &[], &[], &mut rows, 0);
        assert_eq!(
            rows[0],
            Tactic {
                command: 0,
                param: 0,
                command_item: OBJECT_INVALID,
                ..before
            }
        );
    }

    /// 0x007B01CF to 0x007B01EA: the base handed to the test is the row's Condition's ConditionBase in 137, 0 for a
    /// condition with no row. Ability 1 (no AOE_Type) offers the ability command except under a filtering base.
    #[test]
    fn party_tactics_handle_message_validate_action_message_takes_the_conditions_base() {
        /// Fixture: a condition (137) under the filtering base, and one with no row.
        const FILTERED_CONDITION: i32 = 100;
        const NO_ROW_CONDITION: i32 = 101;
        let mut tables = action_tables();
        tables.conditions.push(Row {
            id: FILTERED_CONDITION,
            base: FILTERING_BASE,
            ..Row::default()
        });
        let members = [member(&[1])];
        let check = |condition| {
            let mut rows = [Tactic {
                condition,
                ..full_row(ABILITY_COMMAND, 0)
            }];
            validate_action(&tables, &members, &[], &mut rows, 0);
            rows[0].command
        };
        assert_eq!(check(NO_ROW_CONDITION), ABILITY_COMMAND, "base 0: offered");
        assert_eq!(check(FILTERED_CONDITION), 0, "the filtering base: refused");
    }

    /// 0x007B00B0: Use Ability not offered keeps its row when its param is among the creature's abilities; else refused.
    #[test]
    fn party_tactics_handle_message_validate_action_message_use_ability_falls_back_to_the_param() {
        let tables = action_tables();
        let members = [member(&[1, 6])];
        let check = |param| {
            let mut rows = [full_row(TACTIC_USE_ABILITY, param)];
            let before = rows.clone();
            validate_action(&tables, &members, &[], &mut rows, 0);
            rows == before
        };
        assert!(check(1));
        assert!(!check(6), "not shown in tactics");
        assert!(!check(2), "not the creature's");
    }

    /// 0x007B027B into 0x007B00F9: the row's own CommandItem is the item; Use Item not offered with none (-1) is
    /// refused, with one it is kept when its param (not the item) is a listed item.
    #[test]
    fn party_tactics_handle_message_validate_action_message_use_item_needs_the_rows_item() {
        let tables = action_tables();
        let party_items = [(100, 4), (101, 6)];
        let check = |param, command_item| {
            let mut rows = [Tactic {
                command_item,
                ..full_row(TACTIC_USE_ITEM, param)
            }];
            let before = rows.clone();
            validate_action(&tables, &[], &party_items, &mut rows, 0);
            rows == before
        };
        assert!(check(100, 55));
        assert!(!check(100, OBJECT_INVALID), "no item (0x007B00FE)");
        assert!(!check(101, 55), "an item whose ability does not show");
        assert!(!check(55, 100), "the item is not what is tested");
    }

    /// Every access indexes the rows by the message's row ([message+4]): only that row is written; a row past the end
    /// writes nothing.
    #[test]
    fn party_tactics_handle_message_validate_action_message_touches_only_its_row() {
        let tables = action_tables();
        let mut rows = [full_row(NEVER_COMMAND, 5), full_row(NEVER_COMMAND, 6)];
        let first = rows[0].clone();
        validate_action(&tables, &[], &[], &mut rows, 1);
        assert_eq!(rows[0], first);
        assert_eq!(rows[1].command, 0);
        let before = rows.clone();
        validate_action(&tables, &[], &[], &mut rows, 2);
        assert_eq!(rows, before);
    }

    /// 0x007AED6E: no creature for the id, nothing listed (the false of 0x007AED62).
    #[test]
    fn list_abilities_without_the_creature_lists_none() {
        assert!(list(&[], 1, 0).is_empty());
        let other = Member {
            id: CREATURE + 1,
            ..member(&[1, 2, 3])
        };
        assert!(list(&[other], 1, 0).is_empty());
    }

    /// 0x007AEEAF: only UseType 4.
    #[test]
    fn list_abilities_needs_use_type_4() {
        assert_eq!(list(&[member(&[5, 7, 1])], 1, 0), [1]);
        assert!(list(&[member(&[5, 7])], 1, 0).is_empty());
    }

    /// 0x007AEEB6: only ShowInTactics non-zero.
    #[test]
    fn list_abilities_needs_show_in_tactics() {
        assert_eq!(list(&[member(&[6, 1])], 1, 0), [1]);
        assert!(list(&[member(&[6])], 1, 0).is_empty());
    }

    /// 0x007AEEAB: an ability without an abi_base row fails the reads and is never offered.
    #[test]
    fn list_abilities_skips_an_ability_with_no_row() {
        assert_eq!(list(&[member(&[99, 1])], 1, 0), [1]);
        assert!(list(&[member(&[99])], 1, FILTERING_BASE).is_empty());
    }

    /// 0x007AEECE: with no base condition, or one whose FilterAOE is 0 or that has no row, every UseType 4 shown ability,
    /// whatever its AOE_Type or TargetType.
    #[test]
    fn list_abilities_without_the_filter_takes_any_aoe_and_target_type() {
        let m = [member(&[1, 2, 3, 8])];
        for base in [0, PLAIN_BASE, 99] {
            assert_eq!(list(&m, 1, base), [1, 8, 2, 3], "base {base}");
        }
    }

    /// 0x007AEED9 to 0x007AEEE2: a base whose FilterAOE is set keeps only those with an AOE_Type.
    #[test]
    fn list_abilities_with_the_filter_needs_an_aoe_type() {
        assert_eq!(list(&[member(&[1, 2, 3, 8])], 1, FILTERING_BASE), [8, 2]);
    }

    /// 0x007AEEBD: the target type's bit (0x007AC000: 1, 2 or 4) always passes its test against 7, so the target type does
    /// not change the list and an ability's TargetType is never compared.
    #[test]
    fn list_abilities_is_the_same_for_every_target_type() {
        let m = [member(&[1, 2, 3, 8])];
        for target in [1, 2, 3, 4, 5, 0] {
            assert_eq!(list(&m, target, 0), [1, 8, 2, 3], "target {target}");
            assert_eq!(list(&m, target, FILTERING_BASE), [8, 2], "target {target}, filtered");
        }
    }

    /// 0x007AEF20 over 0x007199D0: talents, then spells, then skills, each in the order given; item abilities (type 4)
    /// never.
    #[test]
    fn list_abilities_walks_talents_spells_skills_in_order_and_never_items() {
        assert_eq!(list(&[member(&[3, 2, 8, 4, 1])], 1, 0), [8, 1, 2, 3]);
        assert!(list(&[member(&[4])], 1, 0).is_empty());
    }

    /// 0x007AEEEF and its callers: the answer "any qualifies" is what offers a Use Ability command (ListCommands 0x007AFE80)
    /// and makes a row's ability param valid (IsCommandValid 0x007B0040).
    #[test]
    fn list_abilities_decides_the_use_ability_command() {
        /// Fixture: a target type row and the Use Ability command type, UseType 4 without UseItem.
        const TARGET: i32 = 1;
        const COMMAND: i32 = TACTIC_USE_ABILITY;
        let mut tables = tables();
        tables.targets.push(Row {
            id: TARGET,
            mask: 1,
            ..Row::default()
        });
        tables.commands.push(Row {
            id: COMMAND,
            follower_ai: 1,
            mask: 1,
            use_type: 4,
            ..Row::default()
        });
        let ability = |a| ability_columns(a);
        let actions = |given: &[i32], base| {
            let members = [member(given)];
            let lists = Lists {
                ability: &ability,
                tables: &tables,
                members: &members,
                pool: &[],
                hero: 0,
                party_items: &[],
            };
            lists.actions(CREATURE, TARGET, base)
        };
        assert_eq!(actions(&[1], 0), [COMMAND]);
        assert!(actions(&[5, 6, 4, 99], 0).is_empty(), "none qualifies");
        assert!(actions(&[1, 3], FILTERING_BASE).is_empty(), "none has an AOE_Type");
        // With no command type offered, IsCommandValid's Use Ability (4) tests its param against the list.
        let members = [member(&[1, 6])];
        let bare = Tables::default();
        let lists = Lists {
            ability: &ability,
            tables: &bare,
            members: &members,
            pool: &[],
            hero: 0,
            party_items: &[],
        };
        let row = |param| Tactic {
            command: COMMAND,
            target_type: TARGET,
            param,
            ..Tactic::default()
        };
        assert!(lists.valid(CREATURE, &row(1), -1));
        assert!(!lists.valid(CREATURE, &row(6), -1), "6 does not show");
    }

    /// ABI_base UseType 2: a mode, what `ListModalAbilities` (0x007AEF50) keeps (CMP [ESP+0x20],2 at 0x007AF02A).
    const USE_TYPE_MODE: i32 = 2;
    /// Fixture: UseType 4, an ability used on a target.
    const USE_TYPE_ABILITY: i32 = 4;

    /// The abilities' columns (UseType, TargetType, AOE_Type, ShowInTactics, AbilityType): the tens are talents, the
    /// twenties spells, the thirties skills, the forties item abilities; the units say the rest. x0 and x1 modes shown in
    /// tactics, x2 a mode not shown, x3 a UseType 4 ability shown; none at all (no row) for anything else.
    fn modal_columns(a: i32) -> AbilityColumns {
        let kind = match a / 10 {
            1 => crate::game::combat::abilities::TALENT,
            2 => crate::game::combat::abilities::SPELL,
            3 => crate::game::combat::abilities::SKILL,
            4 => 4,
            _ => return (0, 0, 0, 0, 0),
        };
        match a % 10 {
            0 | 1 => (USE_TYPE_MODE, 0, 0, 1, kind),
            2 => (USE_TYPE_MODE, 0, 0, 0, kind),
            3 => (USE_TYPE_ABILITY, 1, 0, 1, kind),
            _ => (0, 0, 0, 0, 0),
        }
    }

    /// A member `id` given `abilities` in that order.
    fn member_with(id: u32, abilities: &[i32]) -> Member {
        Member {
            id,
            abilities: abilities.iter().copied().collect(),
            ..Member::default()
        }
    }

    fn modal_lists<'a>(
        ability: &'a dyn Fn(i32) -> AbilityColumns,
        tables: &'a Tables,
        members: &'a [Member],
    ) -> Lists<'a> {
        Lists {
            ability,
            tables,
            members,
            pool: &[],
            hero: 0,
            party_items: &[],
        }
    }

    /// `ListModalAbilities` (0x007AEF50): an ability is listed when its UseType is 2 and its ShowInTactics is set
    /// (0x007AF026-0x007AF036); a UseType 4 one and a mode not shown in tactics are not.
    #[test]
    fn list_modal_abilities_keeps_use_type_2_shown_in_tactics() {
        let tables = Tables::default();
        let members = [member_with(7, &[13, 12, 10, 22, 21, 33, 30])];
        let lists = modal_lists(&modal_columns, &tables, &members);
        assert_eq!(lists.modal_abilities(7), [10, 21, 30]);
    }

    /// `ListModalAbilities` walks the talents, then the spells, then the skills (0x007199D0 for types 1 to 3, the loop at
    /// 0x007AF071), each in the order given; an item ability (type 4) is in none of them.
    #[test]
    fn list_modal_abilities_walks_talents_spells_skills_in_order() {
        let tables = Tables::default();
        let members = [member_with(7, &[31, 20, 11, 40, 30, 10, 21])];
        let lists = modal_lists(&modal_columns, &tables, &members);
        assert_eq!(lists.modal_abilities(7), [11, 10, 20, 21, 31, 30]);
    }

    /// `ListModalAbilities` tests neither the target nor AOE: a mode with no TargetType and no AOE_Type makes a UseType 2
    /// command offered (ListCommands 0x007AFE80) for every target its mask allows, a base condition filtering AOE too.
    #[test]
    fn list_modal_abilities_tests_no_target_and_no_aoe() {
        /// Fixture: the mode command type's row id.
        const MODE_COMMAND: i32 = 9;
        /// Fixture: a base condition whose FilterAOE is set.
        const AOE_BASE: i32 = 4;
        let mut tables = Tables::default();
        for (id, mask) in [(1, 1), (2, 2), (3, 4)] {
            tables.targets.push(Row {
                id,
                follower_ai: 1,
                mask,
                ..Row::default()
            });
        }
        tables.bases.push(Row {
            id: AOE_BASE,
            follower_ai: 1,
            mask: 7,
            filter_aoe: 1,
            ..Row::default()
        });
        tables.commands.push(Row {
            id: MODE_COMMAND,
            follower_ai: 1,
            mask: 7,
            use_type: USE_TYPE_MODE,
            ..Row::default()
        });
        let members = [member_with(7, &[10])];
        let lists = modal_lists(&modal_columns, &tables, &members);
        for target in [1, 2, 3] {
            for base in [0, AOE_BASE] {
                assert_eq!(
                    lists.actions(7, target, base),
                    [MODE_COMMAND],
                    "target {target} base {base}"
                );
            }
        }
    }

    /// `ListModalAbilities`: no creature for the id (0x007AEF6E) or no ABI_base (0x007AEFA1) lists nothing; an ability
    /// with no ABI_base row, whose two GetInt calls answer false (TEST BL,AL at 0x007AF026), is not listed.
    #[test]
    fn list_modal_abilities_without_a_creature_or_table_lists_nothing() {
        let tables = Tables::default();
        let members = [member_with(7, &[10, 21])];
        let lists = modal_lists(&modal_columns, &tables, &members);
        assert!(lists.modal_abilities(8).is_empty(), "no creature");
        let none = |_| (0, 0, 0, 0, 0);
        let lists = modal_lists(&none, &tables, &members);
        assert!(lists.modal_abilities(7).is_empty(), "no table");
        let members = [member_with(7, &[95, 10])];
        let lists = modal_lists(&modal_columns, &tables, &members);
        assert_eq!(lists.modal_abilities(7), [10], "an ability with no row");
    }

    /// `ListModalAbilities`' answer is whether any ability qualifies (0x007AF03E); ListCommands asks it with no list
    /// (0x007AF043): a UseType 2 command is offered exactly where the full list is not empty.
    #[test]
    fn list_modal_abilities_answer_is_whether_the_list_has_one() {
        /// Fixture: the mode command type's row id.
        const MODE_COMMAND: i32 = 9;
        let mut tables = Tables::default();
        tables.targets.push(Row {
            id: 1,
            follower_ai: 1,
            mask: 1,
            ..Row::default()
        });
        tables.commands.push(Row {
            id: MODE_COMMAND,
            follower_ai: 1,
            mask: 1,
            use_type: USE_TYPE_MODE,
            ..Row::default()
        });
        let members = [
            member_with(7, &[12, 13, 30]),
            member_with(8, &[12, 13, 40]),
            member_with(9, &[]),
        ];
        let lists = modal_lists(&modal_columns, &tables, &members);
        for (id, offered) in [(7, true), (8, false), (9, false), (10, false)] {
            assert_eq!(!lists.modal_abilities(id).is_empty(), offered, "creature {id}");
            assert_eq!(
                lists.actions(id, 1, 0).contains(&MODE_COMMAND),
                offered,
                "creature {id}"
            );
        }
    }

    /// `ListTacticModalAbilities` 0x00714D30 over these members (modes per [`modal_columns`]), given its argument.
    fn list_tactic_modal_abilities(members: &[Member], args: &str) -> Vec<i32> {
        let tables = Tables::default();
        modal_lists(&modal_columns, &tables, members).list_tactic_modal_abilities(args)
    }

    /// 0x00714D30 gives `ListModalAbilities` `atoi` of the whole argument (0x00714D6E): blanks and a sign, then the
    /// leading decimal digits only; trailing text, a fraction, an exponent or a second number is ignored; no number is
    /// creature 0.
    #[test]
    fn list_tactic_modal_abilities_reads_the_creature_with_atoi() {
        let members = [member_with(7, &[10]), member_with(70, &[11]), member_with(0, &[20])];
        let list = |a| list_tactic_modal_abilities(&members, a);
        assert_eq!(list("7"), [10]);
        assert_eq!(list("  +7abc"), [10]);
        assert_eq!(list("7.9"), [10]);
        assert_eq!(list("7e1"), [10], "7, not 70");
        assert_eq!(list("7 70"), [10], "the first number only");
        assert_eq!(list("70"), [11]);
        assert_eq!(list(""), [20]);
        assert_eq!(list("x 7"), [20]);
        assert_eq!(list("-x"), [20]);
    }

    /// `atoi` clamps a number past a long to its ends rather than wrapping it; a negative one keeps its 32-bit pattern
    /// as the creature id (pushed as is, 0x00714D78).
    #[test]
    fn list_tactic_modal_abilities_clamps_a_long_and_keeps_a_negative_s_bits() {
        let members = [
            member_with(i32::MAX as u32, &[10]),
            member_with(i32::MIN as u32, &[11]),
            member_with(u32::MAX, &[20]),
            member_with(1, &[30]),
        ];
        let list = |a| list_tactic_modal_abilities(&members, a);
        assert_eq!(list("99999999999"), [10]);
        assert_eq!(list("2147483647"), [10]);
        assert_eq!(list("-99999999999"), [11]);
        assert_eq!(list("-2147483648"), [11]);
        assert_eq!(list("-1"), [20]);
        assert_eq!(list("4294967297"), [10], "clamped, not wrapped to 1");
    }

    /// `_root.fsc_retval` is what `ListModalAbilities` (0x007AEF50) gives for the creature, in its order: modes shown in
    /// tactics, talents then spells then skills.
    #[test]
    fn list_tactic_modal_abilities_answers_list_modal_abilities_in_order() {
        let members = [member_with(7, &[31, 20, 13, 12, 11, 40, 30, 10, 21])];
        assert_eq!(list_tactic_modal_abilities(&members, "7"), [11, 10, 20, 21, 31, 30]);
    }

    /// With nothing listed 0x00714D30 still answers an empty array (null data, count 0, 0x00714D9E): a creature not
    /// there, or one with no mode shown in tactics.
    #[test]
    fn list_tactic_modal_abilities_answers_empty_when_nothing_is_listed() {
        let members = [member_with(7, &[12, 13, 40]), member_with(9, &[])];
        assert_eq!(list_tactic_modal_abilities(&members, "7"), Vec::<i32>::new());
        assert_eq!(list_tactic_modal_abilities(&members, "9"), Vec::<i32>::new());
        assert_eq!(list_tactic_modal_abilities(&members, "8"), Vec::<i32>::new());
        assert_eq!(list_tactic_modal_abilities(&[], "7"), Vec::<i32>::new());
    }

    /// A row with every field its own: `k` sets the copied fields apart from another row's, the item too.
    fn row(k: i32) -> Tactic {
        Tactic {
            enabled: k % 2 == 0,
            target_type: k + 1,
            condition: k + 2,
            command: k + 3,
            param: k + 4,
            target_object: Some(k as u32 + 5),
            condition_object: Some(k as u32 + 6),
            command_item: k as u32 + 7,
            item_tag: format!("tag{k}"),
            item_resref: format!("res{k}"),
        }
    }

    /// `CopyEntryValues` (0x007AE160): lists of two lengths (an empty one counted 0) copy nothing (JNZ at 0x007AE197).
    #[test]
    fn copy_entry_values_of_unequal_lengths_copies_nothing() {
        let from = vec![row(10), row(20), row(30)];
        for len in [0, 2, 4] {
            let mut to: Vec<Tactic> = (0..len).map(|i| row(i * 100 + 1)).collect();
            let before = to.clone();
            copy_entry_values(&from, &mut to);
            assert_eq!(to, before, "{len} rows");
        }
        // An empty source into rows: nothing either.
        let mut to = vec![row(1)];
        copy_entry_values(&[], &mut to);
        assert_eq!(to, [row(1)]);
    }

    /// `CopyEntryValues`, equal lengths: row i of the destination takes row i of the source's Command (+0xA8), CommandParam
    /// (+0xB8), Condition (+0x88), ConditionID (+0x98), Enabled (+0x58), Target (+0x68) and TargetID (+0x78), every row.
    #[test]
    fn copy_entry_values_of_equal_lengths_copies_the_seven_fields_row_by_row() {
        let from = vec![row(10), row(21), row(30)];
        let mut to = vec![row(1), row(100), row(201)];
        copy_entry_values(&from, &mut to);
        for (i, (to, from)) in to.iter().zip(&from).enumerate() {
            assert_eq!(
                (
                    to.command,
                    to.param,
                    to.condition,
                    to.condition_object,
                    to.enabled,
                    to.target_type,
                    to.target_object
                ),
                (
                    from.command,
                    from.param,
                    from.condition,
                    from.condition_object,
                    from.enabled,
                    from.target_type,
                    from.target_object
                ),
                "row {i}"
            );
        }
        // No objects in the source: none in the destination after.
        let mut to = vec![row(1)];
        copy_entry_values(&[Tactic::default()], &mut to);
        assert_eq!((to[0].target_object, to[0].condition_object), (None, None));
        assert!(to[0].enabled);
    }

    /// `CopyEntryValues` writes the seven attributes alone: a destination row's CommandItem (+0xC8) and the item's tag
    /// (+0x128) and resref (+0x144) stay its own.
    #[test]
    fn copy_entry_values_leaves_the_destinations_item() {
        let from = vec![row(10), Tactic::default()];
        let mut to = vec![row(1), row(2)];
        copy_entry_values(&from, &mut to);
        for (i, k) in [(0, 1), (1, 2)] {
            let r = row(k);
            assert_eq!(
                (to[i].command_item, to[i].item_tag.as_str(), to[i].item_resref.as_str()),
                (r.command_item, r.item_tag.as_str(), r.item_resref.as_str()),
                "row {i}"
            );
        }
        // A source row with no item does not take the destination's away.
        assert_ne!(to[1].command_item, OBJECT_INVALID);
    }

    /// `CopyEntryValues` reads the source only and resizes neither list: the source and both lengths as they were.
    #[test]
    fn copy_entry_values_leaves_the_source_and_both_lengths() {
        let from = vec![row(10), row(20)];
        let before = from.clone();
        let mut to = vec![row(1), row(2)];
        copy_entry_values(&from, &mut to);
        assert_eq!(from, before);
        assert_eq!(to.len(), 2);
        // Through its callers: SavePreset (0x007AE780) into a slot, LoadPreset type 1 (0x007AE4B0) from it.
        let mut d = data();
        d.entries[0].item_tag = "kept".into();
        d.custom[1] = vec![row(10), row(20)];
        let slot = d.custom[1].clone();
        assert_eq!(load_preset(&mut d, 1, LOAD_PRESET_CUSTOM), LoadedPreset::Custom);
        assert_eq!(d.custom[1], slot, "the slot is the source");
        assert_eq!((d.entries.len(), d.entries[0].command), (2, 13));
        assert_eq!(d.entries[0].item_tag, "kept");
        let entries = d.entries.clone();
        d.custom[2] = vec![row(1); 3];
        save_preset(&mut d, 2);
        assert_eq!(d.entries, entries, "the list is the source");
        assert_eq!(d.custom[2], vec![row(1); 3], "unequal: not resized, not copied");
    }

    /// Three items whose abilities (1, 2, 4) show in tactics with TargetType 1, 2 and 4, and one (7) with all three
    /// bits; `items` offers those whose TargetType has the target type's bit (0x007AF6C0 over 0x007AC000).
    fn offered(target: i32) -> Vec<i32> {
        let tables = Tables::default();
        let ability = |a: i32| -> AbilityColumns { (4, a, 0, 1, 0) };
        let party_items = [(10, 1), (20, 2), (40, 4), (70, 7)];
        Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items: &party_items,
        }
        .items(target)
    }

    #[test]
    fn target_type_self_maps_to_bit_1() {
        assert_eq!(offered(TARGET_SELF), vec![10, 70]);
    }

    #[test]
    fn target_type_enemy_maps_to_bit_4() {
        assert_eq!(offered(TARGET_ENEMY), vec![40, 70]);
    }

    /// `ListTacticItems` 0x00714770: the items `ListItems` lists for the target type `atol` reads from the argument.
    fn list_tactic_items(party_items: &[(u32, i32)], argument: &str) -> Vec<i32> {
        let tables = Tables::default();
        let ability = |a: i32| -> AbilityColumns { (4, a, 0, 1, 0) };
        Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items,
        }
        .items(crate::scripting::strings::atol(argument))
    }

    /// 0x00714770 sets every id `ListItems` collects (count = (end - begin) >> 2, from index 0), in the inventory's order.
    #[test]
    fn list_tactic_items_answers_every_id_in_the_inventory_order() {
        let party_items = [(70, 7), (40, 4), (10, 1), (20, 2), (50, 4)];
        assert_eq!(
            list_tactic_items(&party_items, &TARGET_ENEMY.to_string()),
            vec![70, 40, 50]
        );
        assert_eq!(list_tactic_items(&party_items, &TARGET_SELF.to_string()), vec![70, 10]);
    }

    /// 0x00714770 with nothing listed still answers: an empty array (count 0, 0x007147DE), not a missing value.
    #[test]
    fn list_tactic_items_answers_empty_when_nothing_is_listed() {
        assert_eq!(list_tactic_items(&[], &TARGET_ENEMY.to_string()), Vec::<i32>::new());
        assert_eq!(
            list_tactic_items(&[(10, 1), (0, 0)], &TARGET_ENEMY.to_string()),
            Vec::<i32>::new()
        );
    }

    /// 0x00714770 gives `ListItems` `atol` of the whole argument: trailing text after the digits is ignored, and an
    /// argument that does not start with a number is target type 0 (any other: bit 2), whatever follows.
    #[test]
    fn list_tactic_items_reads_the_target_type_with_atol() {
        let party_items = [(10, 1), (20, 2), (40, 4)];
        assert_eq!(list_tactic_items(&party_items, &format!("{TARGET_ENEMY}abc")), vec![40]);
        assert_eq!(list_tactic_items(&party_items, &format!(" {TARGET_SELF}.9")), vec![10]);
        assert_eq!(list_tactic_items(&party_items, &format!("{TARGET_SELF}e1")), vec![10]);
        assert_eq!(list_tactic_items(&party_items, &format!("x {TARGET_ENEMY}")), vec![20]);
    }

    /// `PartyTactics::ListItems` (0x007AF6C0) over these items with abi_base answered by `ability`.
    fn list_items(ability: &dyn Fn(i32) -> AbilityColumns, party_items: &[(u32, i32)], target: i32) -> Vec<i32> {
        let tables = Tables::default();
        Lists {
            ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items,
        }
        .items(target)
    }

    /// 0x007AF6C0 walks the inventory from index 0 up and pushes each fitting item's id (+0x4) in that order.
    #[test]
    fn party_tactics_list_items_lists_the_fitting_ids_in_the_inventory_order() {
        let ability = |_: i32| -> AbilityColumns { (4, 7, 0, 1, 0) };
        assert_eq!(
            list_items(&ability, &[(30, 5), (10, 6), (20, 7)], TARGET_ENEMY),
            vec![30, 10, 20]
        );
    }

    /// 0x007AF790: an item whose ability is 0 is skipped before ABI_base is read, even where a row 0 would fit.
    #[test]
    fn party_tactics_list_items_skips_an_item_with_no_ability() {
        let ability = |_: i32| -> AbilityColumns { (4, 7, 0, 1, 0) };
        assert_eq!(list_items(&ability, &[(10, 0), (20, 5)], TARGET_SELF), vec![20]);
    }

    /// 0x007AF7BE: ShowInTactics (0x50A30845) must be nonzero; an ability with no row reads it 0.
    #[test]
    fn party_tactics_list_items_needs_show_in_tactics() {
        let ability = |a| match a {
            5 => (4, 7, 0, 1, 0),
            6 => (4, 7, 0, 0, 0),
            _ => (0, 0, 0, 0, 0),
        };
        assert_eq!(
            list_items(&ability, &[(10, 6), (20, 5), (30, 9)], TARGET_ENEMY),
            vec![20]
        );
    }

    /// 0x007AF7CD: TargetType (0x0F642429) must have the target type's bit; other bits do not stand in for it.
    #[test]
    fn party_tactics_list_items_needs_the_target_types_bit() {
        let ability = |a| match a {
            5 => (4, BIT_OTHER | BIT_ENEMY, 0, 1, 0),
            _ => (0, 0, 0, 0, 0),
        };
        assert!(list_items(&ability, &[(10, 5)], TARGET_SELF).is_empty());
        assert_eq!(list_items(&ability, &[(10, 5)], TARGET_ENEMY), vec![10]);
        assert_eq!(list_items(&ability, &[(10, 5)], 2), vec![10]);
    }

    /// An empty inventory, or one with nothing fitting, lists nothing; the existence test (null vector) answers false,
    /// so `ListCommands` (0x007AFE80) does not offer a UseItem command.
    #[test]
    fn party_tactics_list_items_with_nothing_fitting_is_empty_and_no_use_item_is_offered() {
        let ability = |a| match a {
            5 => (4, BIT_ENEMY, 0, 1, 0),
            _ => (0, 0, 0, 0, 0),
        };
        assert!(list_items(&ability, &[], TARGET_ENEMY).is_empty());
        assert!(list_items(&ability, &[(10, 5)], TARGET_SELF).is_empty());
        let mut tables = Tables::default();
        tables.targets.push(Row {
            id: TARGET_ENEMY,
            mask: 4,
            ..Row::default()
        });
        tables.commands.push(Row {
            id: 7,
            follower_ai: 1,
            mask: 4,
            use_type: 4,
            use_item: true,
            ..Row::default()
        });
        let offered = |party_items: &[(u32, i32)]| {
            Lists {
                ability: &ability,
                tables: &tables,
                members: &[],
                pool: &[],
                hero: 0,
                party_items,
            }
            .actions(0, TARGET_ENEMY, 0)
        };
        assert!(offered(&[]).is_empty());
        assert!(offered(&[(10, 0)]).is_empty());
    }

    /// 0x007AF7DD: the existence test (null vector) answers true at the first fitting item, whatever the rest of the
    /// inventory is (no ability, not shown, another target's), so `ListCommands` (0x007AFE80) offers the UseItem command.
    #[test]
    fn party_tactics_list_items_one_fitting_item_among_others_has_use_item_offered() {
        let ability = |a| match a {
            5 => (4, BIT_ENEMY, 0, 1, 0),
            6 => (4, BIT_ENEMY, 0, 0, 0),
            7 => (4, BIT_SELF, 0, 1, 0),
            _ => (0, 0, 0, 0, 0),
        };
        let mut tables = Tables::default();
        tables.targets.push(Row {
            id: TARGET_ENEMY,
            mask: 4,
            ..Row::default()
        });
        tables.commands.push(Row {
            id: 7,
            follower_ai: 1,
            mask: 4,
            use_type: 4,
            use_item: true,
            ..Row::default()
        });
        let offered = |party_items: &[(u32, i32)]| {
            Lists {
                ability: &ability,
                tables: &tables,
                members: &[],
                pool: &[],
                hero: 0,
                party_items,
            }
            .actions(0, TARGET_ENEMY, 0)
        };
        assert!(offered(&[(10, 0), (12, 6), (13, 7)]).is_empty());
        assert_eq!(offered(&[(10, 0), (12, 6), (13, 7), (11, 5)]), vec![7]);
        assert_eq!(offered(&[(11, 5), (10, 0)]), vec![7]);
    }

    /// The hero (1) and three followers (7, 8 and the highest long), with target types Enemy (one row, mask 4) and a
    /// per-follower one (4, mask 2), each with an action (a command of UseType 0 valid for both).
    const TARGETS_HERO: u32 = 1;
    const PER_FOLLOWER: i32 = 4;
    const HIGHEST: u32 = i32::MAX as u32;

    fn target_tables(with_commands: bool) -> Tables {
        Tables {
            targets: vec![
                Row {
                    id: TARGET_ENEMY,
                    follower_ai: 1,
                    mask: 4,
                    ..Row::default()
                },
                Row {
                    id: PER_FOLLOWER,
                    follower_ai: 1,
                    mask: 2,
                    per_follower: true,
                    ..Row::default()
                },
            ],
            commands: if with_commands {
                vec![Row {
                    id: 1,
                    follower_ai: 1,
                    mask: 6,
                    ..Row::default()
                }]
            } else {
                Vec::new()
            },
            ..Tables::default()
        }
    }

    /// `ListTacticTargets` 0x00714860 over [`target_tables`] and the pool, given its argument.
    fn list_tactic_targets(with_commands: bool, args: &str) -> (Vec<i32>, Vec<i32>) {
        let tables = target_tables(with_commands);
        let ability = |a| ability_columns(a);
        let pool = [
            (TARGETS_HERO, String::new()),
            (7, String::new()),
            (8, String::new()),
            (HIGHEST, String::new()),
        ];
        Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &pool,
            hero: TARGETS_HERO,
            party_items: &[],
        }
        .list_tactic_targets(args)
    }

    /// 0x00714860 gives `ListTargets` `atoi` of the whole argument (0x007148AF): the leading digits only, so trailing
    /// text, a fraction or an exponent is ignored, and an argument with no number is creature 0.
    #[test]
    fn list_tactic_targets_reads_the_creature_with_atoi() {
        let for_7 = (
            vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER],
            vec![-1, 8, HIGHEST as i32],
        );
        assert_eq!(list_tactic_targets(true, "7"), for_7);
        assert_eq!(list_tactic_targets(true, " 7abc"), for_7);
        assert_eq!(list_tactic_targets(true, "7.9"), for_7);
        let for_8 = (
            vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER],
            vec![-1, 7, HIGHEST as i32],
        );
        assert_eq!(list_tactic_targets(true, "8e1"), for_8, "8, not 80");
        let for_none = (
            vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER, PER_FOLLOWER],
            vec![-1, 7, 8, HIGHEST as i32],
        );
        assert_eq!(list_tactic_targets(true, "x 7"), for_none);
        assert_eq!(list_tactic_targets(true, ""), for_none);
    }

    /// `atoi` clamps a number past a long to its ends rather than wrapping it, and a negative one is the creature
    /// as unsigned (-1 is 0xFFFFFFFF, no follower here).
    #[test]
    fn list_tactic_targets_clamps_a_long_and_takes_a_negative_as_unsigned() {
        let for_highest = (vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER], vec![-1, 7, 8]);
        assert_eq!(list_tactic_targets(true, "99999999999"), for_highest);
        assert_eq!(list_tactic_targets(true, "2147483647"), for_highest);
        let every = (
            vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER, PER_FOLLOWER],
            vec![-1, 7, 8, HIGHEST as i32],
        );
        assert_eq!(list_tactic_targets(true, "-1"), every);
        assert_eq!(list_tactic_targets(true, "-99999999999"), every);
    }

    /// `_root.fsc_retval` is every target type `ListTargets` lists, in its order, and `fsc_retval2` one creature id
    /// for each in the same order: -1 for a type that is not per follower, the follower's id for one that is.
    #[test]
    fn list_tactic_targets_answers_the_types_and_their_ids_in_step() {
        let (types, ids) = list_tactic_targets(true, &TARGETS_HERO.to_string());
        assert_eq!(types, vec![TARGET_ENEMY, PER_FOLLOWER, PER_FOLLOWER, PER_FOLLOWER]);
        assert_eq!(ids, vec![-1, 7, 8, HIGHEST as i32]);
        assert_eq!(types.len(), ids.len());
    }

    /// With nothing listed (no target type has an action) both answers are still set, as empty arrays (0x007148EA,
    /// 0x0071493A), not left missing.
    #[test]
    fn list_tactic_targets_answers_empty_arrays_when_nothing_is_listed() {
        assert_eq!(list_tactic_targets(false, "7"), (Vec::new(), Vec::new()));
    }

    /// Fixture: the Hero target type (140 row 5), which `ListTargets` never offers the hero (0x007B0C0E).
    const HERO_TARGET: i32 = 5;
    /// Fixture: the hero of the `ListTargets` tests.
    const LIST_TARGETS_HERO: u32 = 2;

    /// A target type (140) row with FollowerAI set.
    fn listed_target_row(id: i32, mask: i32, per_follower: bool) -> Row {
        Row {
            id,
            follower_ai: 1,
            mask,
            per_follower,
            ..Row::default()
        }
    }

    /// A UseType 0 command type for the follower AI valid for these target bits.
    fn always_command(mask: i32) -> Row {
        Row {
            id: 1,
            follower_ai: 1,
            mask,
            ..Row::default()
        }
    }

    /// `PartyTactics::ListTargets` (0x007B0A80) of `creature` over these tables and pool (hero [`LIST_TARGETS_HERO`]),
    /// abi_base per [`ability_columns`].
    fn list_targets(tables: &Tables, members: &[Member], pool: &[u32], creature: u32) -> (Vec<i32>, Vec<i32>) {
        let ability = |a| ability_columns(a);
        let pool: Vec<(u32, String)> = pool.iter().map(|&m| (m, String::new())).collect();
        Lists {
            ability: &ability,
            tables,
            members,
            pool: &pool,
            hero: LIST_TARGETS_HERO,
            party_items: &[],
        }
        .targets(creature)
    }

    /// 0x007B0AE0 to 0x007B0C5F: the target types in the table's row order, a per-follower one's members in the pool's
    /// order; the types and ids in step.
    #[test]
    fn party_tactics_list_targets_lists_in_row_order_and_the_pools_order() {
        let tables = Tables {
            targets: vec![
                listed_target_row(3, 1, false),
                listed_target_row(4, 1, true),
                listed_target_row(1, 1, false),
            ],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        let (types, ids) = list_targets(&tables, &[], &[9, 7], CREATURE);
        assert_eq!(types, [3, 4, 4, 1]);
        assert_eq!(ids, [-1, 9, 7, -1]);
    }

    /// 0x007B0B37: a target type whose FollowerAI is 0 is not listed, per follower or not.
    #[test]
    fn party_tactics_list_targets_skips_a_target_type_not_for_the_follower_ai() {
        let tables = Tables {
            targets: vec![
                Row {
                    follower_ai: 0,
                    ..listed_target_row(3, 1, false)
                },
                Row {
                    follower_ai: 0,
                    ..listed_target_row(4, 1, true)
                },
                listed_target_row(1, 1, false),
            ],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        assert_eq!(list_targets(&tables, &[], &[7], CREATURE), (vec![1], vec![-1]));
    }

    /// 0x007B0C13 to 0x007B0C4F: a type not per follower, with a command, once with the id -1.
    #[test]
    fn party_tactics_list_targets_lists_a_plain_target_type_once_with_id_minus_1() {
        let tables = Tables {
            targets: vec![listed_target_row(3, 1, false)],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        assert_eq!(list_targets(&tables, &[], &[7, 8], CREATURE), (vec![3], vec![-1]));
    }

    /// 0x007B0C04/0x007B0C0E: the hero is not offered the Hero target type; any other creature is, and the hero the
    /// others.
    #[test]
    fn party_tactics_list_targets_never_offers_the_hero_the_hero_target() {
        let tables = Tables {
            targets: vec![listed_target_row(HERO_TARGET, 1, false), listed_target_row(3, 1, false)],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        assert_eq!(list_targets(&tables, &[], &[], LIST_TARGETS_HERO).0, [3]);
        assert_eq!(list_targets(&tables, &[], &[], CREATURE).0, [HERO_TARGET, 3]);
    }

    /// 0x007B0B91/0x007B0B9D: a per-follower type once for each pool member but the hero and the creature, with its id.
    #[test]
    fn party_tactics_list_targets_lists_a_per_follower_type_for_each_other_follower() {
        let tables = Tables {
            targets: vec![listed_target_row(4, 1, true)],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        let pool = [LIST_TARGETS_HERO, 7, CREATURE, 8];
        assert_eq!(list_targets(&tables, &[], &pool, CREATURE), (vec![4, 4], vec![7, 8]));
        assert_eq!(
            list_targets(&tables, &[], &pool, 7),
            (vec![4, 4], vec![CREATURE as i32, 8])
        );
        assert!(list_targets(&tables, &[], &[], CREATURE).0.is_empty(), "no pool");
    }

    /// 0x007B0BB3/0x007B0C21: a type `ListCommands` has no command for is not listed, in either form.
    #[test]
    fn party_tactics_list_targets_skips_a_target_type_without_a_command() {
        let tables = Tables {
            targets: vec![
                listed_target_row(3, 8, false),
                listed_target_row(4, 8, true),
                listed_target_row(1, 1, false),
                listed_target_row(6, 1, true),
            ],
            commands: vec![always_command(1)],
            ..Tables::default()
        };
        assert_eq!(list_targets(&tables, &[], &[7], CREATURE), (vec![1, 6], vec![-1, 7]));
    }

    /// 0x007B0BA3/0x007B0C13: `ListCommands` asked with base 0, so an ability with no AOE_Type offers a Use Ability
    /// command, and so the target type.
    #[test]
    fn party_tactics_list_targets_asks_list_commands_with_no_base() {
        let tables = Tables {
            targets: vec![listed_target_row(1, 1, false)],
            commands: vec![Row {
                use_type: 4,
                ..always_command(1)
            }],
            ..tables()
        };
        assert_eq!(list_targets(&tables, &[member(&[1])], &[], CREATURE).0, [1]);
        assert!(list_targets(&tables, &[member(&[6])], &[], CREATURE).0.is_empty());
    }

    /// Target types (140) for `ListTacticBaseConditions`, each with its own Type mask: 4, 0, 40, -3 and the long's ends,
    /// and 5, which no base condition is valid for.
    const BASES_TARGET: i32 = 4;
    const BASES_TARGET_TIMES_TEN: i32 = 40;
    const BASES_TARGET_NEGATIVE: i32 = -3;
    const BASES_TARGET_UNSERVED: i32 = 5;

    /// The target types above and their base conditions (139): for 4, 21, 26 and 20 in that row order, plus 27 (no
    /// condition) and 28 (not for the follower AI); for 0 22, i32::MAX 23, i32::MIN 24, -3 25, 40 29. Every base but 27
    /// has one condition (137), shown on Self.
    fn base_condition_tables() -> Tables {
        let target = |id, mask| Row {
            id,
            follower_ai: 1,
            mask,
            ..Row::default()
        };
        let base = |id, mask, follower_ai| Row {
            id,
            follower_ai,
            mask,
            ..Row::default()
        };
        let condition = |id, base| Row {
            id,
            follower_ai: 1,
            base,
            show_on_self: true,
            ..Row::default()
        };
        Tables {
            targets: vec![
                target(BASES_TARGET, 2),
                target(0, 1),
                target(i32::MAX, 4),
                target(i32::MIN, 8),
                target(BASES_TARGET_NEGATIVE, 16),
                target(BASES_TARGET_TIMES_TEN, 32),
                target(BASES_TARGET_UNSERVED, 64),
            ],
            bases: vec![
                base(21, 2, 1),
                base(22, 1, 1),
                base(23, 4, 1),
                base(24, 8, 1),
                base(25, 16, 1),
                base(26, 2, 1),
                base(27, 2, 1),
                base(28, 2, 0),
                base(29, 32, 1),
                base(20, 2, 1),
            ],
            conditions: [20, 21, 22, 23, 24, 25, 26, 28, 29]
                .into_iter()
                .map(|b| condition(100 + b, b))
                .collect(),
            ..Tables::default()
        }
    }

    /// `Lists` over [`base_condition_tables`], given to `f`.
    fn with_base_condition_lists<T>(f: impl FnOnce(&Lists) -> T) -> T {
        let tables = base_condition_tables();
        let ability = |a| ability_columns(a);
        f(&Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items: &[],
        })
    }

    /// `ListTacticBaseConditions` 0x00714A00 over [`base_condition_tables`], given its argument.
    fn list_tactic_base_conditions(args: &str) -> Vec<i32> {
        with_base_condition_lists(|l| l.list_tactic_base_conditions(args))
    }

    /// 0x00714A00 gives `ListBaseConditions` `atoi` of the whole argument (0x00714A3E): blanks and a sign, then the
    /// leading decimal digits only, so trailing text, a fraction or an exponent is ignored; no number is target type 0.
    #[test]
    fn list_tactic_base_conditions_reads_the_target_type_with_atoi() {
        let for_4 = vec![21, 26, 20];
        assert_eq!(list_tactic_base_conditions("4"), for_4);
        assert_eq!(list_tactic_base_conditions("  +4abc"), for_4);
        assert_eq!(list_tactic_base_conditions("4.9"), for_4);
        assert_eq!(list_tactic_base_conditions("4e1"), for_4, "4, not 40");
        assert_eq!(list_tactic_base_conditions("4 40"), for_4, "the first number only");
        assert_eq!(list_tactic_base_conditions("40"), vec![29]);
        assert_eq!(list_tactic_base_conditions(""), vec![22]);
        assert_eq!(list_tactic_base_conditions("x 4"), vec![22]);
        assert_eq!(list_tactic_base_conditions("-x"), vec![22]);
    }

    /// `atoi` clamps a number past a long to its ends rather than wrapping it, and a negative one is the signed target
    /// type itself.
    #[test]
    fn list_tactic_base_conditions_clamps_a_long_and_keeps_a_negative() {
        assert_eq!(list_tactic_base_conditions("99999999999"), vec![23]);
        assert_eq!(list_tactic_base_conditions("2147483647"), vec![23]);
        assert_eq!(list_tactic_base_conditions("-99999999999"), vec![24]);
        assert_eq!(list_tactic_base_conditions("-2147483648"), vec![24]);
        assert_eq!(list_tactic_base_conditions("-3"), vec![25]);
    }

    /// `_root.fsc_retval` is what `ListBaseConditions` (0x007AF570) gives for the target type, in its row order: those
    /// valid for the target's type, for the follower AI and with a condition (27 and 28 are not).
    #[test]
    fn list_tactic_base_conditions_answers_what_list_base_conditions_gives_in_order() {
        with_base_condition_lists(|l| {
            for (args, target) in [
                ("4", BASES_TARGET),
                ("0", 0),
                ("-3", BASES_TARGET_NEGATIVE),
                ("40", BASES_TARGET_TIMES_TEN),
            ] {
                assert_eq!(l.list_tactic_base_conditions(args), l.base_conditions(target), "{args}");
            }
        });
        let got = list_tactic_base_conditions(&BASES_TARGET.to_string());
        assert_eq!(got, vec![21, 26, 20]);
        assert!(!got.contains(&27) && !got.contains(&28));
    }

    /// With nothing listed (a target type no table row has, or one no base condition is valid for) the answer is still
    /// set, as an empty array (0x00714A70), not left missing.
    #[test]
    fn list_tactic_base_conditions_answers_an_empty_array_when_nothing_is_listed() {
        assert_eq!(list_tactic_base_conditions("7"), Vec::<i32>::new());
        assert_eq!(
            list_tactic_base_conditions(&BASES_TARGET_UNSERVED.to_string()),
            Vec::<i32>::new()
        );
    }

    /// The hero of [`list_tactic_conditions`]' pool, which per-follower conditions pass over.
    const CONDITIONS_HERO: u32 = 100;

    /// Conditions (137) for `ListTacticConditions`, each base telling Self (target 1) from any other target: per base
    /// one shown on Self and one not. Base 0: 1, 2; 1: 10, 11; 3: 30, 31; 4: 40, 41; 8 (010): 80, 81; 16 (0x10): 160,
    /// 161; i32::MAX: 70, 71; i32::MIN: 72. Base 9: 91, then 90 per follower; base 5 only 50, not for the follower AI;
    /// base 6 only 60, not shown on Self.
    fn condition_tables() -> Tables {
        let row = |id, base, show_on_self| Row {
            id,
            follower_ai: 1,
            base,
            show_on_self,
            ..Row::default()
        };
        let mut conditions = Vec::new();
        for (base, shown, not) in [
            (0, 1, 2),
            (1, 10, 11),
            (3, 30, 31),
            (4, 40, 41),
            (8, 80, 81),
            (16, 160, 161),
        ] {
            conditions.push(row(shown, base, true));
            conditions.push(row(not, base, false));
        }
        conditions.push(row(70, i32::MAX, true));
        conditions.push(row(71, i32::MAX, false));
        conditions.push(row(72, i32::MIN, true));
        conditions.push(row(91, 9, true));
        conditions.push(Row {
            per_follower: true,
            ..row(90, 9, true)
        });
        conditions.push(Row {
            follower_ai: 0,
            ..row(50, 5, true)
        });
        conditions.push(row(60, 6, false));
        Tables {
            conditions,
            ..Tables::default()
        }
    }

    /// `Lists` over [`condition_tables`] with a pool of the hero, 7 and 8, given to `f`.
    fn with_condition_lists<T>(f: impl FnOnce(&Lists) -> T) -> T {
        let tables = condition_tables();
        let ability = |a| ability_columns(a);
        let pool = [(CONDITIONS_HERO, String::new()), (7, String::new()), (8, String::new())];
        f(&Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &pool,
            hero: CONDITIONS_HERO,
            party_items: &[],
        })
    }

    /// `ListTacticConditions` 0x00714AF0 over [`condition_tables`], given its argument: the conditions only.
    fn list_tactic_conditions(args: &str) -> Vec<i32> {
        with_condition_lists(|l| l.list_tactic_conditions(args).0)
    }

    /// 0x00714AF0 splits at the first space (0x20) only: the base before it, the target after it, where a later space
    /// ends the target's number; a tab splits nothing.
    #[test]
    fn list_tactic_conditions_splits_at_the_first_space() {
        let sep = LIST_TACTIC_CONDITIONS_SEPARATOR;
        assert_eq!(list_tactic_conditions(&format!("3{sep}1")), vec![30]);
        assert_eq!(list_tactic_conditions("3 2"), vec![30, 31]);
        assert_eq!(list_tactic_conditions("1 3"), vec![10, 11], "base 1, target 3");
        assert_eq!(
            list_tactic_conditions("3 1 9"),
            vec![30],
            "the target's text \"1 9\" reads 1"
        );
        assert_eq!(
            list_tactic_conditions("3\t1"),
            vec![30, 31],
            "no space: base and target both 3"
        );
    }

    /// With no space `find` answers npos: base and target are both the whole argument. A space last leaves the target
    /// empty (0), a space first the base.
    #[test]
    fn list_tactic_conditions_reads_both_from_the_whole_argument_with_no_space() {
        assert_eq!(list_tactic_conditions("1"), vec![10], "base 1, target 1 (Self)");
        assert_eq!(list_tactic_conditions("3"), vec![30, 31]);
        assert_eq!(list_tactic_conditions(""), vec![1, 2], "base 0, target 0");
        assert_eq!(list_tactic_conditions("1 "), vec![10, 11], "base 1, target 0");
        assert_eq!(list_tactic_conditions(" 1"), vec![1], "base 0, target 1");
    }

    /// Each number is read by `wcstol` with base 0 (0x004C0950): the prefix picks the base, the leading number only,
    /// 0 for none, clamped to a long.
    #[test]
    fn list_tactic_conditions_reads_each_number_with_wcstol_base_0() {
        assert_eq!(list_tactic_conditions("0x10 1"), vec![160]);
        assert_eq!(list_tactic_conditions("010 1"), vec![80]);
        assert_eq!(list_tactic_conditions("4abc 1"), vec![40]);
        assert_eq!(list_tactic_conditions("+4 1"), vec![40]);
        assert_eq!(list_tactic_conditions("3  1"), vec![30], "the target's blank skipped");
        assert_eq!(list_tactic_conditions("x 1"), vec![1]);
        assert_eq!(list_tactic_conditions("3 0x1"), vec![30]);
        assert_eq!(list_tactic_conditions("3 01"), vec![30]);
        assert_eq!(list_tactic_conditions("3 1.9"), vec![30]);
        assert_eq!(list_tactic_conditions("99999999999 2"), vec![70, 71]);
        assert_eq!(list_tactic_conditions("2147483647 2"), vec![70, 71]);
        assert_eq!(list_tactic_conditions("-99999999999 2"), vec![72]);
    }

    /// `ListConditions` (0x007AEB50) is given the base first and the target type second.
    #[test]
    fn list_tactic_conditions_gives_list_conditions_the_base_then_the_target() {
        with_condition_lists(|l| {
            for (args, base, target) in [("3 1", 3, 1), ("1 3", 1, 3), ("16 1", 16, 1), ("1 16", 1, 16)] {
                assert_eq!(l.list_tactic_conditions(args), l.conditions(base, target), "{args}");
            }
        });
    }

    /// `_root.fsc_retval` is the condition list in row order, `_root.fsc_retval2` its creature ids: -1 for one not per
    /// follower, each pool member but the hero for one that is.
    #[test]
    fn list_tactic_conditions_answers_conditions_and_their_creature_ids() {
        let got = with_condition_lists(|l| l.list_tactic_conditions("9 2"));
        assert_eq!(got, (vec![91, 90, 90], vec![-1, 7, 8]));
        assert!(!got.1.contains(&(CONDITIONS_HERO as i32)));
        assert_eq!(
            with_condition_lists(|l| l.list_tactic_conditions("6 2")),
            (vec![60], vec![-1])
        );
    }

    /// With nothing listed both answers are still set, as empty arrays (0x00714C0C, 0x00714C5C).
    #[test]
    fn list_tactic_conditions_answers_empty_arrays_when_nothing_is_listed() {
        let none = (Vec::<i32>::new(), Vec::<i32>::new());
        with_condition_lists(|l| {
            assert_eq!(l.list_tactic_conditions("5 2"), none, "not for the follower AI");
            assert_eq!(l.list_tactic_conditions("6 1"), none, "not shown on Self");
            assert_eq!(l.list_tactic_conditions("77 2"), none, "no such base");
        });
    }

    /// A condition (137) row for `ListConditions`: for the follower AI, of `base`, shown on Self, not per follower.
    fn condition(id: i32, base: i32) -> Row {
        Row {
            id,
            follower_ai: 1,
            base,
            show_on_self: true,
            ..Row::default()
        }
    }

    /// `PartyTactics::ListConditions` (0x007AEB50) over `conditions`, with the pool `pool` and the hero `hero`.
    fn list_conditions(conditions: Vec<Row>, pool: &[u32], hero: u32, base: i32, target: i32) -> (Vec<i32>, Vec<i32>) {
        let tables = Tables {
            conditions,
            ..Tables::default()
        };
        let ability = |a| ability_columns(a);
        let pool: Vec<(u32, String)> = pool.iter().map(|&m| (m, String::new())).collect();
        Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &pool,
            hero,
            party_items: &[],
        }
        .conditions(base, target)
    }

    /// 0x007AEB50: a row whose FollowerAI is 0 (0x007AEC2E) is never offered, whatever else it is.
    #[test]
    fn party_tactics_list_conditions_skips_rows_not_for_the_follower_ai() {
        let rows = vec![
            Row {
                follower_ai: 0,
                ..condition(1, 3)
            },
            Row {
                follower_ai: 0,
                per_follower: true,
                ..condition(2, 3)
            },
            condition(3, 3),
        ];
        assert_eq!(list_conditions(rows.clone(), &[1, 7], 1, 3, 2), (vec![3], vec![-1]));
        assert_eq!(list_conditions(rows, &[1, 7], 1, 3, TARGET_SELF), (vec![3], vec![-1]));
    }

    /// 0x007AEB50: only the rows whose ConditionBase is the base asked for (0x007AEC3C).
    #[test]
    fn party_tactics_list_conditions_offers_only_the_base_asked_for() {
        let rows = vec![condition(1, 3), condition(2, 4), condition(3, 3), condition(4, 0)];
        assert_eq!(list_conditions(rows.clone(), &[], 0, 3, 2).0, vec![1, 3]);
        assert_eq!(list_conditions(rows.clone(), &[], 0, 4, 2).0, vec![2]);
        assert_eq!(list_conditions(rows.clone(), &[], 0, 0, 2).0, vec![4]);
        assert_eq!(list_conditions(rows, &[], 0, 5, 2).0, Vec::<i32>::new());
    }

    /// 0x007AEB50: on target type 1 (Self) only rows ShowOnSelf 1 (0x007AEC42, 0x007AEC49); on any other target type
    /// ShowOnSelf does not count.
    #[test]
    fn party_tactics_list_conditions_on_self_offers_only_show_on_self() {
        let rows = vec![
            condition(1, 3),
            Row {
                show_on_self: false,
                ..condition(2, 3)
            },
        ];
        assert_eq!(list_conditions(rows.clone(), &[], 0, 3, TARGET_SELF).0, vec![1]);
        for target in [0, 2, TARGET_ENEMY, 5, -1] {
            assert_eq!(
                list_conditions(rows.clone(), &[], 0, 3, target).0,
                vec![1, 2],
                "target {target}"
            );
        }
    }

    /// 0x007AEB50: a row not per follower is offered once with creature -1 (0x007AED18), however large the pool.
    #[test]
    fn party_tactics_list_conditions_offers_a_plain_row_once_with_no_creature() {
        for pool in [&[][..], &[1][..], &[1, 7, 8][..]] {
            assert_eq!(
                list_conditions(vec![condition(5, 3)], pool, 1, 3, 2),
                (vec![5], vec![-1]),
                "{pool:?}"
            );
        }
    }

    /// 0x007AEB50: a per-follower row once for each pool member but the hero (0x007AECAB), in the pool's order, each with its id
    /// (0x007AECD5); the hero is left out wherever it stands in the pool, and a pool of the hero alone offers it not at all.
    #[test]
    fn party_tactics_list_conditions_offers_a_per_follower_row_for_each_member_but_the_hero() {
        let rows = vec![Row {
            per_follower: true,
            ..condition(5, 3)
        }];
        assert_eq!(
            list_conditions(rows.clone(), &[8, 1, 7], 1, 3, 2),
            (vec![5, 5], vec![8, 7])
        );
        assert_eq!(list_conditions(rows.clone(), &[1], 1, 3, 2), (vec![], vec![]));
        assert_eq!(list_conditions(rows, &[], 1, 3, 2), (vec![], vec![]));
    }

    /// 0x007AEB50: the table's row order, each row's entries together, the two lists parallel.
    #[test]
    fn party_tactics_list_conditions_keeps_row_order_and_parallel_lists() {
        let rows = vec![
            condition(30, 3),
            Row {
                per_follower: true,
                ..condition(10, 3)
            },
            condition(20, 3),
        ];
        let (list, ids) = list_conditions(rows, &[1, 7, 8], 1, 3, 2);
        assert_eq!(list, vec![30, 10, 10, 20]);
        assert_eq!(ids, vec![-1, 7, 8, -1]);
        assert_eq!(list.len(), ids.len());
    }

    /// 0x007AEB50's answer (0x007AED36) is whether anything is offered: `ListBaseConditions` (0x007AF570) offers a base only
    /// where it has a condition for the target type, so a base whose only condition is per follower is lost with the hero
    /// alone, and one not shown on Self is lost on Self.
    #[test]
    fn party_tactics_list_conditions_decides_which_bases_are_offered() {
        let base = |id| Row {
            id,
            follower_ai: 1,
            mask: 1,
            ..Row::default()
        };
        let tables = Tables {
            conditions: vec![
                condition(1, 10),
                Row {
                    per_follower: true,
                    ..condition(2, 20)
                },
                Row {
                    show_on_self: false,
                    ..condition(3, 30)
                },
            ],
            bases: vec![base(10), base(20), base(30), base(40)],
            targets: vec![
                Row {
                    id: TARGET_SELF,
                    follower_ai: 1,
                    mask: 1,
                    ..Row::default()
                },
                Row {
                    id: 2,
                    follower_ai: 1,
                    mask: 1,
                    ..Row::default()
                },
            ],
            ..Tables::default()
        };
        let ability = |a| ability_columns(a);
        for (pool, target, offered) in [
            (vec![1, 7], 2, vec![10, 20, 30]),
            (vec![1], 2, vec![10, 30]),
            (vec![1, 7], TARGET_SELF, vec![10, 20]),
        ] {
            let pool: Vec<(u32, String)> = pool.into_iter().map(|m| (m, String::new())).collect();
            let lists = Lists {
                ability: &ability,
                tables: &tables,
                members: &[],
                pool: &pool,
                hero: 1,
                party_items: &[],
            };
            assert_eq!(lists.base_conditions(target), offered, "target {target}, pool {pool:?}");
        }
    }

    /// 0x007AEB50 with no table 137 (0x007AEB72): nothing offered.
    #[test]
    fn party_tactics_list_conditions_offers_nothing_without_the_table() {
        assert_eq!(list_conditions(Vec::new(), &[1, 7], 1, 0, 2), (vec![], vec![]));
        assert_eq!(
            list_conditions(Vec::new(), &[1, 7], 1, 3, TARGET_SELF),
            (vec![], vec![])
        );
    }

    /// A base condition (139) row: for the follower AI, valid for `mask`.
    fn base_row(id: i32, mask: i32) -> Row {
        Row {
            id,
            follower_ai: 1,
            mask,
            ..Row::default()
        }
    }

    /// A target type (140) row of Type `mask`, for the follower AI.
    fn target_row(id: i32, mask: i32) -> Row {
        Row {
            id,
            follower_ai: 1,
            mask,
            ..Row::default()
        }
    }

    /// `PartyTactics::ListBaseConditions` (0x007AF570) over the tables, with the pool `pool` and the hero 1.
    fn list_base_conditions_with(tables: &Tables, pool: &[u32], target: i32) -> Vec<i32> {
        let ability = |a| ability_columns(a);
        let pool: Vec<(u32, String)> = pool.iter().map(|&m| (m, String::new())).collect();
        Lists {
            ability: &ability,
            tables,
            members: &[],
            pool: &pool,
            hero: 1,
            party_items: &[],
        }
        .base_conditions(target)
    }

    /// [`list_base_conditions_with`] with a pool of the hero (1) and 7.
    fn list_base_conditions(tables: &Tables, target: i32) -> Vec<i32> {
        list_base_conditions_with(tables, &[1, 7], target)
    }

    /// 0x007AF570: a target type with no 140 row, or Type 0 (0x007AF5D4, 0x007AF5DF), offers no base at all.
    #[test]
    fn party_tactics_list_base_conditions_needs_the_target_types_type() {
        let tables = Tables {
            bases: vec![base_row(10, -1)],
            targets: vec![target_row(2, 0)],
            conditions: vec![condition(1, 10)],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), Vec::<i32>::new(), "Type 0");
        assert_eq!(list_base_conditions(&tables, 3), Vec::<i32>::new(), "no row");
    }

    /// 0x007AF570: a base whose FollowerAI is 0 (0x007AF652) is not offered.
    #[test]
    fn party_tactics_list_base_conditions_skips_bases_not_for_the_follower_ai() {
        let tables = Tables {
            bases: vec![
                Row {
                    follower_ai: 0,
                    ..base_row(10, 1)
                },
                base_row(20, 1),
            ],
            targets: vec![target_row(2, 1)],
            conditions: vec![condition(1, 10), condition(2, 20)],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![20]);
    }

    /// 0x007AF570: a base only where its ValidForTarget shares a bit with the target type's Type (0x007AF65D).
    #[test]
    fn party_tactics_list_base_conditions_needs_a_shared_target_bit() {
        let tables = Tables {
            bases: vec![base_row(10, 1), base_row(20, 2), base_row(30, 6), base_row(40, 0)],
            targets: vec![target_row(2, 2), target_row(3, 1), target_row(4, 8)],
            conditions: [10, 20, 30, 40].iter().map(|&b| condition(b + 1, b)).collect(),
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![20, 30]);
        assert_eq!(list_base_conditions(&tables, 3), vec![10]);
        assert_eq!(list_base_conditions(&tables, 4), Vec::<i32>::new());
    }

    /// 0x007AF570 asks `ListConditions` (0x007AEB50) of the base with the same target type: a base with no condition, one whose
    /// only condition is not shown on Self (on Self), or one whose only condition is per follower with no member but the hero,
    /// is not offered.
    #[test]
    fn party_tactics_list_base_conditions_needs_a_condition_for_the_target() {
        let tables = Tables {
            bases: vec![base_row(10, 1), base_row(20, 1), base_row(30, 1), base_row(40, 1)],
            targets: vec![target_row(TARGET_SELF, 1), target_row(2, 1)],
            conditions: vec![
                condition(1, 10),
                Row {
                    show_on_self: false,
                    ..condition(2, 20)
                },
                Row {
                    per_follower: true,
                    ..condition(3, 30)
                },
            ],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![10, 20, 30]);
        assert_eq!(list_base_conditions(&tables, TARGET_SELF), vec![10, 30]);
        assert_eq!(list_base_conditions_with(&tables, &[1], 2), vec![10, 20]);
    }

    /// 0x007AF570: the bases in table 139's row order, each once however many conditions it has.
    #[test]
    fn party_tactics_list_base_conditions_keeps_row_order_once_each() {
        let tables = Tables {
            bases: vec![base_row(30, 1), base_row(10, 1), base_row(20, 1)],
            targets: vec![target_row(2, 1)],
            conditions: vec![
                condition(1, 10),
                condition(2, 10),
                Row {
                    per_follower: true,
                    ..condition(3, 30)
                },
                condition(4, 20),
            ],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![30, 10, 20]);
    }

    /// 0x007AF570 reads only the target type's Type from 140, not its FollowerAI: a target type not for the follower AI
    /// still has its bases.
    #[test]
    fn party_tactics_list_base_conditions_ignores_the_target_types_follower_ai() {
        let tables = Tables {
            bases: vec![base_row(10, 1)],
            targets: vec![Row {
                follower_ai: 0,
                ..target_row(2, 1)
            }],
            conditions: vec![condition(1, 10)],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![10]);
    }

    /// 0x007AF570's answer is whether a base was offered (0x007AF6A1); `ListTacticBaseConditions` (0x00714A00) passes the list
    /// on, empty where none is.
    #[test]
    fn party_tactics_list_base_conditions_answers_empty_when_none_is_offered() {
        let tables = Tables {
            bases: vec![base_row(10, 1)],
            targets: vec![target_row(2, 1)],
            conditions: vec![condition(1, 99)],
            ..Tables::default()
        };
        assert_eq!(list_base_conditions(&tables, 2), Vec::<i32>::new());
        let ability = |a| ability_columns(a);
        let lists = Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 1,
            party_items: &[],
        };
        assert_eq!(lists.list_tactic_base_conditions("2"), Vec::<i32>::new());
        let tables = Tables {
            conditions: vec![condition(1, 10)],
            ..tables
        };
        assert_eq!(list_base_conditions(&tables, 2), vec![10]);
    }

    #[test]
    fn any_other_target_type_maps_to_bit_2() {
        for target in [0, 2, 4, 5, -1, i32::MIN, i32::MAX] {
            assert_eq!(offered(target), vec![20, 70], "target type {target}");
        }
    }

    /// A party holding an item of ability 5 (shown in tactics, TargetType 1: self), one of ability 6 (not shown), one with no
    /// ability, and one of ability 7 (shown, TargetType 4: an enemy).
    fn item_columns(a: i32) -> AbilityColumns {
        match a {
            5 => (4, 1, 0, 1, 0),
            6 => (4, 7, 0, 0, 0),
            7 => (4, 4, 0, 1, 0),
            _ => (0, 0, 0, 0, 0),
        }
    }

    /// `PartyTactics::ListCommands` (0x007AFE80): a command type of UseType 4 with UseItem is offered when the party holds an item
    /// that fits the target (the jump at 0x007AFFC4 into `ListItems`), not otherwise.
    #[test]
    fn party_tactics_list_commands_offers_use_item_where_the_party_has_one() {
        /// Fixture: the Use Item command type's row id.
        const USE_ITEM_COMMAND: i32 = 7;
        /// Fixture: a target type row whose mask is the Self bit.
        const SELF_TARGET: i32 = 1;
        /// Fixture: the Self bit of a target mask and of an item ability's TargetType.
        const SELF_BIT: i32 = 1;
        /// Fixture: UseType 4, a command that uses an ability or an item.
        const USE_TYPE_ABILITY: i32 = 4;
        /// Fixture: an item whose ability shows in tactics for Self (`columns`).
        const FITTING_ITEM: (u32, i32) = (10, 5);
        /// Fixture: an item whose ability does not show in tactics (`columns`).
        const HIDDEN_ITEM: (u32, i32) = (11, 6);
        let mut tables = Tables::default();
        tables.targets.push(Row {
            id: SELF_TARGET,
            mask: SELF_BIT,
            ..Default::default()
        });
        tables.commands.push(Row {
            id: USE_ITEM_COMMAND,
            follower_ai: 1,
            mask: SELF_BIT,
            use_type: USE_TYPE_ABILITY,
            use_item: true,
            ..Default::default()
        });
        let ability = |a| item_columns(a);
        let with = |items: &[(u32, i32)]| {
            let lists = Lists {
                ability: &ability,
                tables: &tables,
                members: &[],
                pool: &[],
                hero: 0,
                party_items: items,
            };
            lists.actions(0, SELF_TARGET, 0)
        };
        assert_eq!(with(&[FITTING_ITEM]), [USE_ITEM_COMMAND]);
        assert!(with(&[HIDDEN_ITEM]).is_empty());
    }

    /// `PartyTactics::IsCommandValid` (0x007B0040): a Use Item row (7) given an item (0x007B00FE) is valid when its param, not the
    /// item, is among the listed items' ids (0x007B012B); with item -1 it is not.
    #[test]
    fn party_tactics_is_command_valid_tests_the_param_against_the_items() {
        let tables = Tables::default();
        let ability = |a| item_columns(a);
        let party_items = [(10, 5), (11, 6)];
        let lists = Lists {
            ability: &ability,
            tables: &tables,
            members: &[],
            pool: &[],
            hero: 0,
            party_items: &party_items,
        };
        let row = |param| Tactic {
            command: crate::game::combat::tactics::TACTIC_USE_ITEM,
            target_type: 1,
            param,
            ..Tactic::default()
        };
        assert!(lists.valid(0, &row(10), 99), "param 10 is a listed item");
        assert!(!lists.valid(0, &row(99), 10), "the item argument is not what is tested");
        assert!(
            !lists.valid(0, &row(11), 99),
            "an item whose ability does not show is not listed"
        );
        assert!(!lists.valid(0, &row(10), -1), "no item given (0x007B00FE)");
    }

    fn panel(rows: usize, custom_rows: usize) -> TacticsData {
        let marked = |command| Tactic {
            command,
            ..Tactic::default()
        };
        TacticsData {
            enabled: false,
            dirty: true,
            entries: (0..rows).map(|i| marked(i as i32 + 1)).collect(),
            presets: vec![2001, 0],
            custom: vec![(0..custom_rows).map(|i| marked(i as i32 + 10)).collect(); 3],
            ..TacticsData::default()
        }
    }

    /// `HandleMessage_LoadPreset` (0x007AE4B0): Dirty written 0 first (0x007AE4C9) whatever the type and index.
    #[test]
    fn party_tactics_handle_message_load_preset_clears_dirty_on_every_path() {
        for (index, kind) in [
            (0, LOAD_PRESET_SCRIPT),
            (1, LOAD_PRESET_SCRIPT),
            (-1, LOAD_PRESET_SCRIPT),
            (1, LOAD_PRESET_CUSTOM),
            (9, LOAD_PRESET_CUSTOM),
            (-1, LOAD_PRESET_CUSTOM),
            (0, 0),
            (5, 3),
        ] {
            let mut t = panel(2, 2);
            load_preset(&mut t, index, kind);
            assert!(!t.dirty, "index {index} type {kind}");
        }
    }

    /// Type 2 (0x007AE4B0): Enabled 1 (0x007AE4E2) before the index is tested, so a missing preset still enables.
    #[test]
    fn party_tactics_handle_message_load_preset_script_enables_before_the_index_is_tested() {
        for index in [0, 1, 5, -1] {
            let mut t = panel(2, 2);
            load_preset(&mut t, index, LOAD_PRESET_SCRIPT);
            assert!(t.enabled, "index {index}");
        }
    }

    /// Type 2 (0x007AE4B0): the id at `PresetIdList[index]` handed on for `ForScript_SetTacticPresetID` only where the index is not
    /// negative (0x007AE4F3), in range (0x007AE519) and the id nonzero (0x007AE530).
    #[test]
    fn party_tactics_handle_message_load_preset_script_takes_a_nonzero_id_in_range() {
        let mut t = panel(2, 2);
        assert_eq!(load_preset(&mut t, 0, LOAD_PRESET_SCRIPT), LoadedPreset::Script(2001));
        assert_eq!(
            load_preset(&mut t, 1, LOAD_PRESET_SCRIPT),
            LoadedPreset::Nothing,
            "id 0"
        );
        assert_eq!(
            load_preset(&mut t, 2, LOAD_PRESET_SCRIPT),
            LoadedPreset::Nothing,
            "one past the end"
        );
        assert_eq!(
            load_preset(&mut t, -1, LOAD_PRESET_SCRIPT),
            LoadedPreset::Nothing,
            "negative"
        );
    }

    /// Type 2 (0x007AE4B0) leaves the rows, PresetIndex and PresetType to the scripts: none is written here.
    #[test]
    fn party_tactics_handle_message_load_preset_script_leaves_rows_and_preset() {
        let mut t = panel(2, 2);
        t.preset_index = 2;
        t.preset_type = 1;
        let rows = t.entries.clone();
        assert_eq!(load_preset(&mut t, 0, LOAD_PRESET_SCRIPT), LoadedPreset::Script(2001));
        assert_eq!(t.entries, rows);
        assert_eq!((t.preset_index, t.preset_type), (2, 1));
    }

    /// Type 1 (0x007AE4B0): Enabled 1 (0x007AE5A9) before the index is tested; a slot index negative or past the slots
    /// (0x007AE5BA, 0x007AE5DE) changes nothing else.
    #[test]
    fn party_tactics_handle_message_load_preset_custom_out_of_range_only_enables() {
        for index in [3, 9, -1] {
            let mut t = panel(2, 2);
            t.preset_index = 2;
            t.preset_type = 1;
            let rows = t.entries.clone();
            assert_eq!(
                load_preset(&mut t, index, LOAD_PRESET_CUSTOM),
                LoadedPreset::Nothing,
                "index {index}"
            );
            assert!(t.enabled, "index {index}");
            assert_eq!(t.entries, rows, "index {index}");
            assert_eq!((t.preset_index, t.preset_type), (2, 1), "index {index}");
        }
    }

    /// Type 1 (0x007AE4B0): the slot's rows over the list's by `CopyEntryValues` (0x007AE5F6), only for equal lengths; the slot
    /// itself is read only.
    #[test]
    fn party_tactics_handle_message_load_preset_custom_copies_equal_lengths_from_the_slot() {
        let mut t = panel(2, 2);
        let slot = t.custom[1].clone();
        assert_eq!(load_preset(&mut t, 1, LOAD_PRESET_CUSTOM), LoadedPreset::Custom);
        assert_eq!((t.entries[0].command, t.entries[1].command), (10, 11));
        assert_eq!(t.custom[1], slot);
        let mut t = panel(2, 3);
        assert_eq!(load_preset(&mut t, 2, LOAD_PRESET_CUSTOM), LoadedPreset::Custom);
        assert_eq!(t.entries.len(), 2, "not resized");
        assert_eq!(
            (t.entries[0].command, t.entries[1].command),
            (1, 2),
            "unequal lengths copy nothing"
        );
    }

    /// Type 1 (0x007AE4B0), index in range: PresetIndex the index (0x007AE60E) and PresetType 1 (0x007AE61D), even where unequal
    /// lengths copied no row.
    #[test]
    fn party_tactics_handle_message_load_preset_custom_sets_preset_index_and_type() {
        for custom_rows in [2, 3] {
            let mut t = panel(2, custom_rows);
            load_preset(&mut t, 2, LOAD_PRESET_CUSTOM);
            assert_eq!((t.preset_index, t.preset_type), (2, 1), "{custom_rows} rows");
        }
    }

    /// The tutorial event (0x430, the calls at 0x007AE581 and 0x007AE681) follows only a loaded preset: the result names one
    /// (`Script` or `Custom`) only then, and Off never does.
    #[test]
    fn party_tactics_handle_message_load_preset_names_a_load_only_when_one_happened() {
        assert_eq!(TRAINING_PRESET_LOADED, 0x430);
        let loaded = |index, kind| load_preset(&mut panel(2, 2), index, kind) != LoadedPreset::Nothing;
        assert!(loaded(0, LOAD_PRESET_SCRIPT));
        assert!(loaded(1, LOAD_PRESET_CUSTOM));
        assert!(!loaded(1, LOAD_PRESET_SCRIPT));
        assert!(!loaded(5, LOAD_PRESET_CUSTOM));
        assert!(!loaded(0, 0));
        assert!(!loaded(1, 3));
    }

    /// Off (0x007AE4B0, any type but 1 and 2, the branch at 0x007AE59E): Enabled, PresetIndex and PresetType 0 (0x007AE6A0,
    /// 0x007AE6C1, 0x007AE6CC) whatever the index.
    #[test]
    fn party_tactics_handle_message_load_preset_off_clears_enabled_and_preset() {
        for (index, kind) in [(0, 0), (2, 3), (-1, -5)] {
            let mut t = panel(2, 2);
            t.enabled = true;
            t.preset_index = 2;
            t.preset_type = 1;
            assert_eq!(load_preset(&mut t, index, kind), LoadedPreset::Nothing);
            assert!(!t.enabled, "type {kind}");
            assert_eq!((t.preset_index, t.preset_type), (0, 0), "type {kind}");
        }
    }

    /// Off: every row `PartyTacticEntry::Reset` (0x007AE71F) and then its Enabled written 0 (the call at 0x007AE750), so no row
    /// reads enabled, whatever Reset leaves.
    #[test]
    fn party_tactics_handle_message_load_preset_off_leaves_every_row_reset_and_disabled() {
        let mut t = panel(2, 2);
        for e in &mut t.entries {
            e.enabled = true;
            e.param = 4;
            e.condition = 6;
        }
        let expected: Vec<Tactic> = t
            .entries
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.reset();
                e.enabled = false;
                e
            })
            .collect();
        load_preset(&mut t, 0, 0);
        assert_eq!(t.entries, expected);
        assert!(t.entries.iter().all(|e| !e.enabled && e.command == 0));
    }

    /// `HandleMessage_SavePresetMessage` (0x007AE780): the slot's rows are copied only where as many as the list's, and the slot is
    /// the preset all the same.
    #[test]
    fn party_tactics_handle_message_save_preset_copies_only_equal_lengths() {
        let mut t = panel(2, 2);
        let rows = t.entries.clone();
        save_preset(&mut t, 0);
        assert_eq!((t.custom[0][0].command, t.custom[0][1].command), (1, 2));
        assert_eq!(t.entries, rows, "the list is the source");
        let mut t = panel(2, 3);
        save_preset(&mut t, 1);
        assert_eq!(t.custom[1].len(), 3);
        assert_eq!(t.custom[1][0].command, 10, "not resized, not copied");
        assert_eq!(t.entries.len(), 2);
    }

    /// `HandleMessage_SavePresetMessage` (0x007AE780): a slot past the custom ones (0x007AE7AF) changes nothing at all (a negative
    /// one, 0x007AE78E, never reaches `save_preset`: the screen's handler drops it as no `usize`).
    #[test]
    fn party_tactics_handle_message_save_preset_slot_out_of_range_changes_nothing() {
        for slot in [3, 9] {
            let mut t = panel(2, 2);
            t.preset_index = 2;
            t.preset_type = 1;
            let before = t.clone();
            save_preset(&mut t, slot);
            assert_eq!(t, before, "slot {slot}");
        }
    }

    /// `HandleMessage_SavePresetMessage` (0x007AE780), slot in range: PresetIndex the slot (0x007AE7FA), PresetType 1 (0x007AE811) and
    /// Dirty 0 (0x007AE81C), also where unequal lengths copied nothing.
    #[test]
    fn party_tactics_handle_message_save_preset_makes_the_slot_the_clean_preset() {
        for custom_rows in [2, 3] {
            let mut t = panel(2, custom_rows);
            assert!(t.dirty);
            save_preset(&mut t, 2);
            assert_eq!(
                (t.preset_index, t.preset_type, t.dirty),
                (2, 1, false),
                "{custom_rows} rows"
            );
        }
    }

    /// `HandleMessage_SavePresetMessage` (0x007AE780) writes neither Enabled nor any slot but the one saved to.
    #[test]
    fn party_tactics_handle_message_save_preset_leaves_enabled_and_other_slots() {
        for enabled in [false, true] {
            let mut t = panel(2, 2);
            t.enabled = enabled;
            let others = (t.custom[0].clone(), t.custom[2].clone());
            save_preset(&mut t, 1);
            assert_eq!(t.enabled, enabled);
            assert_eq!((t.custom[0].clone(), t.custom[2].clone()), others);
        }
    }
}
