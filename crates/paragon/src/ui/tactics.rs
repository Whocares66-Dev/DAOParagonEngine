//! The tactics screen: the game's tactics.gfx (the full-screen GUI `Tactics`, scene 0x17, layer 3, the book), opened by
//! the navbar's button and the key (`ToggleFullScreenGUI Tactics`), over the creature the interface has selected
//! (`GUI.SelectedChar`). The tactics themselves are paragon-script's model (combat.rs's `TacticsData`, the exe's
//! `PartyTactics`); this file is the screen: the paths the movie reads and writes, its messages, and the lists it is
//! offered (`ListTactic*`).
//!
//! What was taken from where:
//! - The movie (tactics.gfx's ActionScript, decompiled under DAOLib's `build\gfx\tactics_as`; classes `Tactics`,
//!   `TacticRow`, `ConditionPicker`, `ActionPicker`, `PresetPicker`, `BehaviourPicker`): the paths under
//!   `GUI.SelectedChar.Tactics` (`Enabled`, `Dirty`, `PresetType`, `PresetIndex`, `PresetIdList`, `NumCustomSlots`,
//!   `TacticsList.<n>.Enabled/Target/TargetID/Condition/ConditionID/Command/CommandParam/CommandItem/ItemName/ItemIcon`),
//!   the behaviour as `GUI.SelectedChar.Attributes.18.Total`; the rows written by `SetValue` and read back at once.
//! - The engine (DAOLib dev/PARTY.md, "Tactics: the engine's share" and "The tactics screen's messages"; dev/GUI.md,
//!   "The tactics screen" and section 5): the rows are the creature's `PartyTactics` attributes, written straight by the
//!   movie's SetValue, so they write through at once (seen in play, GUI.md); `DirtyPreset` 0x007AD100, `SavePreset`
//!   0x007AE780, `LoadPreset` 0x007AE4B0, `SetBehaviour` 0x007AD120, `RefreshTacticsData` 0x007AD170, `ValidateAction`
//!   0x007B0170 (read again here: it checks the row with `ForScript_SetTacticEntry` 0x007B0040 and, refused, sets
//!   Command 0, CommandParam 0 and CommandItem -1).
//! - The lists (read here in the exe, GOG addresses): `ListTacticTargets` 0x00714860 over 0x007B0A80,
//!   `ListTacticBaseConditions` 0x00714A00 over 0x007AF570, `ListTacticConditions` 0x00714AF0 over 0x007AEB50,
//!   `ListTacticActions` 0x00714E20 over 0x007AFE80, `ListTacticAbilities` 0x00714FD0 over 0x007AED50,
//!   `ListTacticModalAbilities` 0x00714D30 over 0x007AEF50, `ListTacticItems` 0x00714770 over 0x007AF6C0 (the target
//!   type's ability mask 0x007AC000: Self 1, Enemy 4, any other 2). The column hashes resolved with DAOLib's
//!   tools/gda.py CRC.
//!
//! - A row's item (#215): `CommandItem` is the row's `command_item` (`PartyTacticEntry` +0xC8), written by the movie's
//!   PickAction; `RefreshTacticsData` runs the engine's item refresh (`paragon_script::refresh_tactic_items`, 0x007ACDF0)
//!   at the next sync with the world, which gives the row the item's tag, resref and ability; `ItemName` and `ItemIcon`
//!   are the item's (its template's name and icon, else its base item's), or, the item gone, the saved resref's
//!   (0x007532E0, with the message's flag). The movie sees them when the list token changes (`digest`).
//! - The abilities offered: the creature's talents, spells and skills, each in the order given
//!   (`paragon_script::Abilities::talents_spells_skills`, as 0x007AED50 walks 0x007199D0's vectors).
//!
//! Not done (each an issue): the items (`ListTacticItems` answers none: the items' abilities are not offered, and so no
//! Use Item action), the save-preset dialog's custom names, the tutorial highlight.

use crate::ui::tree::{Member, Tree};
use paragon_script::{OBJECT_INVALID, TACTIC_USE_ITEM, Tactic, TacticsData};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

/// The creatures whose `RefreshTacticsData` came (with its flag), run against the world at the next sync: the movie's
/// message reaches the tree, the items are the world's.
static REFRESH: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

/// What the item refresh gave each item a row uses (`ItemName` +0xD8, `ItemIcon` +0x100), by its resref: the screen's to
/// show (the scripts read neither).
static SHOWN: Mutex<Option<HashMap<String, (String, String)>>> = Mutex::new(None);

/// The data tree's root of the screen's creature's tactics.
pub const TOKEN: &str = "GUI.SelectedChar.Tactics";

/// One row of a tactics table, the columns the builders read (absent read 0).
#[derive(Clone, Copy, Debug, Default)]
struct Row {
    id: i32,
    follower_ai: i32,
    /// 140 Type, 139 and 141 ValidForTarget.
    mask: i32,
    per_follower: bool,
    /// 137 ConditionBase, ShowOnSelf.
    base: i32,
    show_on_self: bool,
    /// 141 UseType and UseItem; 139 FilterAOE.
    use_type: i32,
    use_item: bool,
    filter_aoe: i32,
}

/// The four tactics tables (137 conditions, 139 base conditions, 140 target types, 141 command types) in row order, and
/// the abilities' columns as asked; made once, on the movie's first ask.
#[derive(Default)]
pub struct Tables {
    made: bool,
    conditions: Vec<Row>,
    bases: Vec<Row>,
    targets: Vec<Row>,
    commands: Vec<Row>,
    /// ABI_base (table 1): UseType, TargetType, AOE_Type, ShowInTactics, AbilityType, by ability.
    abilities: RefCell<HashMap<i32, (i32, i32, i32, i32, i32)>>,
}

impl Tables {
    pub fn make(&mut self, install: &daolib_sys::Index) {
        if self.made {
            return;
        }
        self.made = true;
        let n = |t: i32, row: i32, c: &str| {
            install
                .worksheet_cell(t, row, c)
                .ok()
                .and_then(|c| c.number())
                .unwrap_or(0.0) as i32
        };
        let rows = |t: i32| install.worksheet_rows(t).unwrap_or_default();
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

    fn target_type(&self, target: i32) -> i32 {
        self.targets.iter().find(|r| r.id == target).map_or(0, |r| r.mask)
    }

    fn ability(&self, install: &daolib_sys::Index, a: i32) -> (i32, i32, i32, i32, i32) {
        *self.abilities.borrow_mut().entry(a).or_insert_with(|| {
            let n = |c: &str| {
                install
                    .worksheet_cell(1, a, c)
                    .ok()
                    .and_then(|c| c.number())
                    .unwrap_or(0.0) as i32
            };
            (
                n("UseType"),
                n("TargetType"),
                n("AOE_Type"),
                n("ShowInTactics"),
                n("AbilityType"),
            )
        })
    }
}

/// The lists the screen is offered, for a creature of the party (the engine's builders, the module's head says which).
pub struct Lists<'a> {
    pub install: &'a daolib_sys::Index,
    pub tables: &'a Tables,
    pub members: &'a [Member],
    /// The party's pool, with names.
    pub pool: &'a [(u32, String)],
    pub hero: u32,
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
                m.abilities
                    .talents_spells_skills(|a| Some(self.tables.ability(self.install, a).4))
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
                4 if r.use_item => !self.items(target).is_empty(),
                4 => !self.abilities(creature, target, base).is_empty(),
                2 => !self.modal_abilities(creature).is_empty(),
                _ => false,
            })
            .map(|r| r.id)
            .collect()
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
                let (use_type, _, aoe, show, _) = self.tables.ability(self.install, a);
                use_type == 4 && show != 0 && (!filter || aoe != 0)
            })
            .collect()
    }

    /// 0x007AEF50: the creature's abilities whose UseType is 2 (a mode) and ShowInTactics is set.
    pub fn modal_abilities(&self, creature: u32) -> Vec<i32> {
        self.abilities_of(creature)
            .into_iter()
            .filter(|&a| {
                let (use_type, _, _, show, _) = self.tables.ability(self.install, a);
                use_type == 2 && show != 0
            })
            .collect()
    }

    /// 0x007AF6C0: the party's items whose ability fits the target's mask and shows in tactics. Not done: none.
    pub fn items(&self, _target: i32) -> Vec<i32> {
        Vec::new()
    }

    /// `ForScript_SetTacticEntry` (0x007B0040), as ValidateAction asks it: the command is among the actions; else Use
    /// Ability (4) with its ability among the abilities, or Use Item (7) with an item among the items.
    pub fn valid(&self, creature: u32, t: &Tactic, item: i32) -> bool {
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
            4 => self.abilities(creature, t.target_type, base).contains(&t.param),
            7 if item != -1 => self.items(t.target_type).contains(&item),
            _ => false,
        }
    }
}

/// The value of a list token as the movie observes it (`GUI.SelectedChar.Tactics.TacticsList`): its rows in one string,
/// so a change of any row or of the creature tells the observer (inferred: the engine's list attribute's value was not
/// read; the movie's observer only rebuilds the list).
fn digest(id: u32, t: &TacticsData) -> String {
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
fn object(o: Option<u32>) -> String {
    o.map_or_else(|| "-1".into(), |o| o.to_string())
}

/// A path below `GUI.SelectedChar.Tactics`, for the creature `id`.
pub fn get(id: u32, t: &TacticsData, rest: &[&str]) -> Option<String> {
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

/// The screen's messages that touch only the rows, taken as the movie sends them (it reads the rows straight after:
/// ValidateAction's Command, LoadPreset's rows): `DirtyPreset`, `ValidateAction <row>`, `SavePreset <slot>`,
/// `RefreshTacticsData`, and `LoadPreset <index> <type>` of types 0 and 1. True where it was one; `pending` is set where
/// the rows changed. A predefined preset (type 2) and `SetBehaviour` need the world: `message`.
pub fn hook_message(
    tree: &mut Tree,
    lists_tables: &Tables,
    install: Option<&daolib_sys::Index>,
    message: &str,
) -> bool {
    let Some(rest) = message.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    let Some(at) = tree.members.get(tree.selected).map(|m| m.id) else {
        return true;
    };
    match name {
        // 0x007AD100.
        "DirtyPreset" => {
            if let Some(t) = tree.members[tree.selected].tactics.as_mut() {
                t.dirty = true;
            }
        }
        // 0x007AD170: the item refresh of every row (0x007AD070), run with the world at the next sync (`apply_pending`).
        "RefreshTacticsData" => {
            let flag = n.first().is_some_and(|f| *f != 0);
            REFRESH.lock().unwrap().push((at, flag));
        }
        // 0x007B0170: the row checked as SetTacticEntry would take it; refused, Command 0, CommandParam 0 and CommandItem
        // -1 (the item's strings are not written: the next refresh clears them).
        "ValidateAction" => {
            let (Some(row), Some(install)) = (n.first().and_then(|r| usize::try_from(*r).ok()), install) else {
                return true;
            };
            let Some(e) = tree.members[tree.selected]
                .tactics
                .as_ref()
                .and_then(|t| t.entries.get(row))
                .cloned()
            else {
                return true;
            };
            let lists = Lists {
                install,
                tables: lists_tables,
                members: &tree.members,
                pool: &tree.pool,
                hero: tree.hero,
            };
            if !lists.valid(at, &e, -1) {
                let e = &mut tree.members[tree.selected]
                    .tactics
                    .as_mut()
                    .expect("read above")
                    .entries[row];
                e.command = 0;
                e.param = 0;
                e.command_item = OBJECT_INVALID;
            }
        }
        // 0x007AE780: the rows copied into the custom slot, which becomes the preset.
        "SavePreset" => {
            let Some(slot) = n.first().and_then(|s| usize::try_from(*s).ok()) else {
                return true;
            };
            let Some(t) = tree.members[tree.selected].tactics.as_mut() else {
                return true;
            };
            if slot < t.custom.len() {
                let rows = &mut t.custom[slot];
                rows.resize(t.entries.len(), Tactic::default());
                for (to, from) in rows.iter_mut().zip(&t.entries) {
                    copy_preset_fields(from, to);
                }
                t.preset_index = slot as u8;
                t.preset_type = 1;
                t.dirty = false;
            }
        }
        // 0x007AE4B0, types 0 and 1: Dirty 0; Off: disabled, no preset, every row reset (0x007ABEC0: enabled, the rest 0,
        // no item, TargetID and ConditionID kept); custom: enabled, the rows the slot's.
        "LoadPreset" if n.get(1).is_some_and(|ty| *ty != 2) => {
            let (Some(&index), Some(&kind)) = (n.first(), n.get(1)) else {
                return true;
            };
            let Some(t) = tree.members[tree.selected].tactics.as_mut() else {
                return true;
            };
            t.dirty = false;
            if kind == 0 {
                t.enabled = false;
                t.preset_index = 0;
                t.preset_type = 0;
                t.entries.iter_mut().for_each(Tactic::reset);
            } else if let Some(rows) = usize::try_from(index).ok().and_then(|i| t.custom.get(i)).cloned() {
                t.enabled = true;
                // The slot's rows over the list's, which keeps its length (SetNumTactics resizes both); a row past the
                // slot's end takes a default row's fields (inferred: the reading doesn't say).
                for (i, e) in t.entries.iter_mut().enumerate() {
                    copy_preset_fields(rows.get(i).unwrap_or(&Tactic::default()), e);
                }
                t.preset_index = index as u8;
                t.preset_type = 1;
            }
        }
        _ => return false,
    }
    tree.tactics_written = Some(at);
    true
}

/// The preset copy (0x007AE160): Command, CommandParam, Condition, ConditionID, Enabled, Target and TargetID, as raw
/// words with no notification; a row's item (`command_item`, its tag and resref) is left as it was.
fn copy_preset_fields(from: &Tactic, to: &mut Tactic) {
    to.command = from.command;
    to.param = from.param;
    to.condition = from.condition;
    to.condition_object = from.condition_object;
    to.enabled = from.enabled;
    to.target_type = from.target_type;
    to.target_object = from.target_object;
}

/// The rows the interface changed put into the script world (the screen's writes are the creature's own attributes, so
/// they are the world's at once; Paragon's tree is a copy, so they are put back before the world is read again). Then a
/// `RefreshTacticsData` that came runs the item refresh on the world's rows (`refresh_tactic_items`, 0x007ACDF0), the
/// items' names and icons are found (`shown_items`, with the install and the talk tables), and the rows go back into the
/// tree.
pub fn apply_pending(
    tree: &mut Tree,
    world: &mut paragon_script::World,
    look: Option<(&daolib_sys::Index, &crate::conversation::dialogue::Talks)>,
) {
    let Some(id) = tree.tactics_written.take() else { return };
    if let Some(t) = tree.members.iter().find(|m| m.id == id).and_then(|m| m.tactics.clone()) {
        paragon_script::restore_tactics(world, id, t);
    }
    let asked: Vec<(u32, bool)> = std::mem::take(&mut *REFRESH.lock().unwrap());
    for (who, flag) in asked {
        if !paragon_script::refresh_tactic_items(world, who) {
            continue;
        }
        let rows = paragon_script::tactics_of(world, who);
        if let (Some((install, talks)), Some(rows)) = (look, rows.as_ref()) {
            shown_items(world, install, talks, rows, flag);
        }
        if let Some(m) = tree.members.iter_mut().find(|m| m.id == who) {
            m.tactics = rows;
        }
    }
}

/// The item refresh's `ItemName` and `ItemIcon` of each Use Item row (0x007ACDF0): of a live item, its template's
/// LocalizedName and Icon, else its base item's NameStrRef and DefaultIcon (as the inventory's items are named); of a
/// gone one, with the message's flag, the saved resref's template (0x007532E0). Kept by resref.
fn shown_items(
    world: &paragon_script::World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    rows: &TacticsData,
    flag: bool,
) {
    let mut shown = SHOWN.lock().unwrap();
    let shown = shown.get_or_insert_with(HashMap::new);
    for e in rows
        .entries
        .iter()
        .filter(|e| e.command == TACTIC_USE_ITEM && !e.item_resref.is_empty())
    {
        let live = world.get(e.command_item).filter(|o| o.item.is_some());
        if live.is_none() && !flag {
            continue;
        }
        let file = install
            .read(&format!("{}.uti", e.item_resref))
            .ok()
            .and_then(|b| daolib_sys::Item::parse(&b).ok());
        let base_item = live.and_then(|o| o.item.as_ref()).map(|i| i.base_item);
        let base = |column: &str| base_item.and_then(|b| install.worksheet_cell(6, b, column).ok());
        let name = file
            .as_ref()
            .and_then(|g| talks.text_of(|strings| g.loc_text(daolib_sys::ItemLoc::LocalizedName, strings)))
            .or_else(|| {
                base("NameStrRef")
                    .and_then(|c| c.number())
                    .and_then(|n| talks.string(n as u32))
            })
            .unwrap_or_else(|| e.item_tag.clone());
        let icon = file
            .as_ref()
            .and_then(|g| g.text(daolib_sys::ItemText::Icon))
            .map(|i| i.trim_end_matches(".dds").to_owned())
            .filter(|i| !i.is_empty())
            .or_else(|| base("DefaultIcon").and_then(|c| c.text().map(str::to_owned)))
            .unwrap_or_default();
        shown.insert(e.item_resref.to_ascii_lowercase(), (name, icon));
    }
}

/// A row's `ItemName` (or `ItemIcon`) as the refresh last set it: blank but for a Use Item row with an item's resref.
fn shown(e: &Tactic, name: bool) -> String {
    if e.command != TACTIC_USE_ITEM || e.item_resref.is_empty() {
        return String::new();
    }
    SHOWN
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|s| s.get(&e.item_resref.to_ascii_lowercase()))
        .map(|(n, i)| if name { n.clone() } else { i.clone() })
        .unwrap_or_default()
}

/// Each frame before the tree is made again: the screen's writes into the world.
pub(crate) fn sync(
    tree: bevy::prelude::Res<crate::ui::gui::SharedTree>,
    mut world: bevy::prelude::ResMut<crate::scripting::ScriptWorld>,
    install: Option<bevy::prelude::Res<crate::world::level::Install>>,
    talks: Option<bevy::prelude::Res<crate::conversation::dialogue::Talks>>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.tactics_written.is_some() {
        let look = install.as_ref().map(|i| &*i.0).zip(talks.as_deref());
        apply_pending(&mut t, &mut world.0, look);
    }
}

/// The messages that need the world: `LoadPreset <index> 2` (a predefined preset: Enabled 1, Dirty 0, then
/// SetTacticPresetID of PresetIdList[index], whose event 83 has the scripts fill the rows) and `SetBehaviour <b>`
/// (property 18, PROPERTY_SIMPLE_AI_BEHAVIOR, set). True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &crate::ui::gui::SharedTree,
    world: &mut crate::scripting::ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::Talks,
) -> bool {
    use paragon_script::{Host as _, Machine, Value};
    let Some(rest) = message.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    if !matches!(name, "LoadPreset" | "SetBehaviour") {
        return false;
    }
    let who = {
        let mut t = tree.0.lock().unwrap();
        apply_pending(&mut t, &mut world.0, Some((install, talks)));
        t.members.get(t.selected).map(|m| m.id)
    };
    let Some(who) = who else { return true };
    match name {
        "LoadPreset" => {
            let (Some(&index), Some(2)) = (n.first(), n.get(1).copied()) else {
                return true;
            };
            let Some(mut t) = paragon_script::tactics_of(&world.0, who) else {
                return true;
            };
            let Some(&preset) = usize::try_from(index).ok().and_then(|i| t.presets.get(i)) else {
                return true;
            };
            t.dirty = false;
            t.enabled = true;
            paragon_script::restore_tactics(&mut world.0, who, t);
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                let mut m = Machine::default();
                m.push(Value::Int(preset));
                m.push(Value::Object(who));
                if let Err(e) = f.call(&mut m, 366, 2) {
                    bevy::log::warn!("gui: tactics preset {preset}: {e}");
                }
            });
            bevy::log::info!("gui: tactics of {who}: preset {preset} loaded");
        }
        _ => {
            let Some(&behaviour) = n.first() else { return true };
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                let mut m = Machine::default();
                m.push(Value::Int(1));
                m.push(Value::Float(behaviour as f32));
                m.push(Value::Int(18));
                m.push(Value::Object(who));
                if let Err(e) = f.call(&mut m, 740, 4) {
                    bevy::log::warn!("gui: tactics behaviour {behaviour}: {e}");
                }
            });
            bevy::log::info!("gui: tactics of {who}: behaviour {behaviour}");
        }
    }
    true
}

/// A creature's name by its id (`GetObjectNameByID`, the per-follower targets' and conditions' names): one of the pool's,
/// else blank (inferred: any object's name in the engine).
pub fn name_of(pool: &[(u32, String)], id: i64) -> String {
    pool.iter()
        .find(|(m, _)| i64::from(*m) == id)
        .map_or_else(String::new, |(_, name)| name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            custom: vec![Vec::new(); 3],
            ..TacticsData::default()
        }
    }

    #[test]
    fn the_movie_reads_and_writes_the_rows() {
        let mut t = data();
        assert_eq!(get(7, &t, &["TacticsList", "0", "Target"]).as_deref(), Some("3"));
        assert_eq!(get(7, &t, &["TacticsList", "0", "TargetID"]).as_deref(), Some("-1"));
        // A new row is on: PartyTacticEntry's ctor (0x007AD310) writes Enabled 1 last.
        assert_eq!(get(7, &t, &["TacticsList", "1", "Enabled"]).as_deref(), Some("1"));
        assert_eq!(get(7, &t, &["PresetIdList", "1"]).as_deref(), Some("2004"));
        assert_eq!(get(7, &t, &["NumCustomSlots"]).as_deref(), Some("3"));
        assert_eq!(get(7, &t, &["TacticsList", "2", "Target"]), None);
        assert_eq!(count(Some(&t), "GUI.SelectedChar.Tactics.TacticsList"), Some(2));
        assert_eq!(count(Some(&t), "GUI.SelectedChar.Tactics.PresetIdList"), Some(2));
        assert_eq!(count(None, "GUI.SelectedChar.Tactics.TacticsList"), Some(0));
        assert_eq!(count(Some(&t), "Party.Members"), None);
        let before = get(7, &t, &["TacticsList"]);
        assert!(set(&mut t, &["TacticsList", "1", "Condition"], "12"));
        assert!(set(&mut t, &["TacticsList", "1", "TargetID"], "-1"));
        assert!(set(&mut t, &["TacticsList", "1", "ConditionID"], "2147483647"));
        assert!(set(&mut t, &["TacticsList", "1", "Enabled"], "1"));
        assert!(set(&mut t, &["Enabled"], "0"));
        assert!(!set(&mut t, &["Dirty"], "1"));
        assert_eq!(t.entries[1].condition, 12);
        assert!(t.entries[1].enabled && !t.enabled);
        assert_eq!(t.entries[1].condition_object, None);
        assert_ne!(get(7, &t, &["TacticsList"]), before);
    }

    #[test]
    fn presets_save_and_load_and_a_dirty_mark() {
        let mut tree = Tree {
            members: vec![Member {
                id: 7,
                tactics: Some(data()),
                ..Member::default()
            }],
            selected: 0,
            ..Tree::default()
        };
        let tables = Tables::default();
        let t = |tree: &Tree| tree.members[0].tactics.clone().unwrap();
        for (m, check) in [
            ("GUI.SelectedChar.Tactics.SavePreset 2", 0),
            ("GUI.SelectedChar.Tactics.DirtyPreset", 1),
            ("GUI.SelectedChar.Tactics.LoadPreset 0 0", 2),
            ("GUI.SelectedChar.Tactics.LoadPreset 2 1", 3),
        ] {
            assert!(hook_message_rows(&mut tree, &tables, m));
            assert_eq!(tree.tactics_written, Some(7));
            tree.tactics_written = None;
            let d = t(&tree);
            match check {
                0 => {
                    assert_eq!(d.custom[2], d.entries);
                    assert_eq!((d.preset_type, d.preset_index, d.dirty), (1, 2, false));
                }
                1 => assert!(d.dirty),
                2 => {
                    assert!(!d.enabled && !d.dirty && d.preset_type == 0);
                    assert!(d.entries.iter().all(|e| e.enabled && e.command == 0));
                }
                _ => {
                    assert!(d.enabled);
                    assert_eq!(d.entries[0].command, 2);
                }
            }
        }
        assert!(!hook_message_rows(&mut tree, &tables, "GUI.SelectedChar.EquipItem 3"));
    }

    /// #215: the movie's item pick writes the row's `command_item`; RefreshTacticsData runs the engine's item refresh on
    /// the world at the next sync and the rows come back; "Off" keeps the rows' per-follower objects.
    #[test]
    fn an_item_pick_is_the_rows_item_and_the_refresh_reaches_the_world() {
        let mut world = paragon_script::World::default();
        let area = world.add(paragon_script::ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(paragon_script::ObjectType::Creature, "c", "c", area, [0.0; 3]);
        world.get_mut(c).unwrap().state.insert("follower_state", 2);
        let mut rows = data();
        rows.entries[0].command = TACTIC_USE_ITEM;
        rows.entries[0].item_tag = "gen_im_potion".into();
        rows.entries[0].item_resref = "gen_im_hlth_pot".into();
        rows.entries[1].command = 4;
        rows.entries[1].item_tag = "stale".into();
        rows.entries[1].target_object = Some(c);
        assert!(paragon_script::restore_tactics(&mut world, c, rows.clone()));
        let mut tree = Tree {
            members: vec![Member {
                id: c,
                tactics: Some(rows),
                ..Member::default()
            }],
            selected: 0,
            ..Tree::default()
        };
        // PickAction: CommandItem the item's id (one not in the world: it was used up), then RefreshList's message.
        let t = tree.members[0].tactics.as_mut().unwrap();
        assert!(set(t, &["TacticsList", "0", "CommandItem"], "9999"));
        assert_eq!(t.entries[0].command_item, 9999);
        assert_eq!(get(c, t, &["TacticsList", "0", "CommandItem"]).as_deref(), Some("9999"));
        assert!(set(t, &["TacticsList", "1", "CommandItem"], ""));
        assert_eq!(t.entries[1].command_item, OBJECT_INVALID);
        let before = get(c, t, &["TacticsList"]);
        let tables = Tables::default();
        assert!(hook_message(
            &mut tree,
            &tables,
            None,
            "GUI.SelectedChar.Tactics.RefreshTacticsData 1"
        ));
        apply_pending(&mut tree, &mut world, None);
        let t = tree.members[0].tactics.as_ref().unwrap();
        // The item gone: no id, its tag and resref kept; a row of another command loses its strings.
        assert_eq!(
            (t.entries[0].command_item, t.entries[0].item_tag.as_str()),
            (OBJECT_INVALID, "gen_im_potion")
        );
        assert_eq!(get(c, t, &["TacticsList", "0", "CommandItem"]).as_deref(), Some("-1"));
        assert!(t.entries[1].item_tag.is_empty());
        assert_ne!(
            get(c, t, &["TacticsList"]),
            before,
            "the token changes, so the movie reads the rows again"
        );
        assert_eq!(paragon_script::tactics_of(&world, c).as_ref(), Some(t));
        // Off: each row reset, its objects kept.
        assert!(hook_message(
            &mut tree,
            &tables,
            None,
            "GUI.SelectedChar.Tactics.LoadPreset 0 0"
        ));
        let t = tree.members[0].tactics.as_ref().unwrap();
        assert_eq!(t.entries[1].target_object, Some(c));
        assert!(
            t.entries
                .iter()
                .all(|e| e.enabled && e.command == 0 && e.command_item == OBJECT_INVALID)
        );
    }

    /// `hook_message` for the messages that read no table (ValidateAction's does, and is not tested here).
    fn hook_message_rows(tree: &mut Tree, tables: &Tables, message: &str) -> bool {
        hook_message(tree, tables, None, message)
    }
}
