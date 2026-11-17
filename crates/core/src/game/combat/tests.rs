//! Tests of a creature in a fight: its properties, abilities, threat, tactics and body bag; and [`call`], which the
//! crate's other tests run a script function with.

use super::body_bag::BODY_BAG;
use super::script_commands::WEAPON_DEFAULT;
use super::tactics::{TACTIC_USE_ITEM, Tactic, TacticsData, refresh_tactic_items, restore_tactics, tactics_of};
use super::threat::{decay_threat, update_threat};
use crate::scripting::commands::names::{
    ADD_ABILITY, ADD_TACTIC_PRESET_ID, CAN_USE_CONDITIONED_ABILITY, CHAR_GEN_CLEAR_ABILITY_LIST,
    CLEAR_CREATURE_PROPERTIES, CLEAR_ENEMY_THREAT, CLEAR_PERCEPTION_LIST, CLEAR_THREAT_TABLE,
    DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, DEPRECATED_GET_MAX_HEALTH, GET_ABILITIES_DUE_TO_AOES, GET_ABILITY_COUNT,
    GET_ABILITY_LIST, GET_ACTIVE_WEAPON_SET, GET_APPEARANCE_TYPE, GET_CAN_DIE_PERMANENTLY, GET_COMBAT_STATE,
    GET_CONDITIONED_ABILITIES, GET_CREATURE_ATTRIBUTE, GET_CREATURE_BODY_BAG, GET_CREATURE_GENDER,
    GET_CREATURE_GORE_LEVEL, GET_CREATURE_MANA, GET_CREATURE_MAX_MANA, GET_CREATURE_MAX_STAMINA, GET_CREATURE_PROPERTY,
    GET_CREATURE_PROPERTY_TYPE, GET_CREATURE_RACIAL_TYPE, GET_CREATURE_STAMINA, GET_HEALTH, GET_NUM_TACTICS,
    GET_PERCEIVED_CREATURE_LIST, GET_REMAINING_COOLDOWN, GET_TACTIC_COMMAND, GET_TACTIC_COMMAND_ITEM_TAG,
    GET_TACTIC_COMMAND_PARAM, GET_TACTIC_CONDITION, GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_PRESET_ID,
    GET_TACTIC_TARGET_OBJECT, GET_TACTIC_TARGET_TYPE, GET_THREAT_ENEMY, GET_THREAT_TABLE_SIZE,
    GET_THREAT_VALUE_BY_INDEX, GET_THREAT_VALUE_BY_OBJECT_ID, GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING,
    GET_WEAPON_BASE_DAMAGE, GET_WEAPON_STRENGTH_MODIFIER, GET_WEAPON_STYLE, HAS_ABILITY, HAS_DEATH_EFFECT,
    IS_ABILITY_AVAILABLE, IS_CONJURING, IS_DEAD, IS_MOVING, IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING,
    IS_PERCEIVING_HOSTILES, IS_PLOT, IS_TACTIC_ENABLED, PLAY_ADDITIVE_ANIMATION, PRINT_INTEGER, REMOVE_ABILITY,
    SET_ABILITY_RESULT, SET_APPEARANCE_TYPE, SET_COMBAT_STATE, SET_COOLDOWN, SET_CREATURE_GENDER,
    SET_CREATURE_GORE_LEVEL, SET_CREATURE_MANA, SET_CREATURE_MAX_MANA, SET_CREATURE_MAX_STAMINA, SET_CREATURE_PROPERTY,
    SET_CREATURE_RACIAL_TYPE, SET_CREATURE_STAMINA, SET_DEAD, SET_FOLLOWER_STATE, SET_MAX_HEALTH, SET_NUM_TACTICS,
    SET_REACTION_OVERRIDE, SET_TACTIC_ENTRY, SET_TACTIC_PRESET_ID, SPAWN_BODY_BAG, SWITCH_WEAPON_SET,
    TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY, UPDATE_THREAT_TABLE,
};
use std::sync::Arc;

/// Fixture: The health a script's resurrection sets in `appearance_gender_race_gore_and_death_effect`.
const HEALED: f32 = 25.0;

use super::*;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Calls a script function with its arguments (the first first) as `caller`, and returns
/// what it left on the stack.
pub(crate) fn call(world: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(world)).unwrap();
    machine.stack().to_vec()
}

fn creature(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = area;
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    // The player's group, as a template gives it (a creature with none has -1).
    world.get_mut(c).unwrap().state.insert("group", 0);
    c
}

use Value::{Float as F, Int as I, Object as O};

/// abi_base (m2da 1) as the ability tests need it: 100 a talent (GUIType 5) at level 3 and
/// STR 12, conditioned on melee and shield; 101 a spell (GUIType 6) after 100, for a warrior or
/// a mage; 102 an item ability conditioned on modal ability 200. 103 has no row.
struct AbilityRows;

impl crate::world::game::Data for AbilityRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // guitypes' CombatTraining: GUIType 20 has it. apr_base's AppearanceRestrictionGroup by row.
        match (table, column, row) {
            (111, "CombatTraining", 20) => return Some(1),
            (111, "CombatTraining", _) => return Some(0),
            (2, "AppearanceRestrictionGroup", 5) => return Some(2),
            (2, "AppearanceRestrictionGroup", _) => return Some(0),
            _ => {}
        }
        if table != 1 {
            return None;
        }
        let cells: &[(&str, i32)] = match row {
            100 => &[
                ("AbilityType", 1),
                ("GUIType", 5),
                ("PrereqLevel", 3),
                ("PrereqAttribute", 1),
                ("PrereqAttValue", 12),
                ("Conditions", 0x3),
            ],
            101 => &[
                ("AbilityType", 2),
                ("NameStrRef", 777),
                ("GUIType", 6),
                ("PrereqAbility", 100),
                ("Conditions", 0xA00),
            ],
            102 => &[("AbilityType", 4), ("Conditions", 0x10), ("Condition_Mode", 200)],
            // A combat-training chain, in `AbilityChains::Build`'s tree (UseType not 0): 110 the root (depth 1), 111
            // under it (2), 112 under that (3).
            110 => &[("AbilityType", 1), ("UseType", 1), ("GUIType", 20)],
            111 => &[
                ("AbilityType", 1),
                ("UseType", 1),
                ("GUIType", 20),
                ("PrereqAbility", 110),
            ],
            112 => &[
                ("AbilityType", 1),
                ("UseType", 1),
                ("GUIType", 20),
                ("PrereqAbility", 111),
            ],
            // A talent of another GUI type with the same depth is not asked for a rank.
            113 => &[
                ("AbilityType", 1),
                ("UseType", 1),
                ("GUIType", 5),
                ("PrereqAbility", 110),
            ],
            114 => &[("AbilityType", 2), ("Conditions", 0x100), ("Condition_AppGroup", 2)],
            // A sustained mode needing a ranged weapon (Rapid Shot's condition).
            115 => &[("AbilityType", 1), ("Conditions", 0x4)],
            _ => return None,
        };
        Some(cells.iter().find(|c| c.0 == column).map_or(0, |c| c.1))
    }
    /// The rows `AbilityChains::Build` (0x0062E050) reads in order; properties.gda's rows up to the class, each ID its index.
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        match table {
            1 => Some(ABILITY_ROW_IDS.len() as i32),
            crate::world::properties::PROPERTIES_TABLE => Some(super::ability::CURRENT_CLASS + 1),
            _ => None,
        }
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        match table {
            1 => ABILITY_ROW_IDS.get(usize::try_from(index).ok()?).copied(),
            crate::world::properties::PROPERTIES_TABLE => Some(index),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    /// properties.gda's Type for STR, health, the level and the class.
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        let kind = match (table, column, row) {
            (98, "Type", 1) => "ATTRIBUTE",
            (98, "Type", 7) => "DEPLETABLE",
            (98, "Type", 15) => "SIMPLE",
            (crate::world::properties::PROPERTIES_TABLE, "Type", super::ability::CURRENT_CLASS) => "SIMPLE",
            _ => return None,
        };
        Some(kind.into())
    }
}

/// Fixture: [`AbilityRows`]' row 102, conditioned (Conditions 0x10) on the mode [`MODE_OF_102`].
const MODE_CONDITIONED: i32 = 102;
/// Fixture: row 102's Condition_Mode.
const MODE_OF_102: i32 = 200;

/// `use_conditions` of [`MODE_CONDITIONED`] with every condition asked, for a creature whose active modal list
/// (`CCCreatureStats` +0xF8) holds `modal`, in that order.
fn mode_condition(modal: &[i32]) -> (bool, Option<i32>) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    w.get_mut(c).unwrap().creature.modal = modal.to_vec();
    use_conditions(&w, Some(&AbilityRows), &Default::default(), c, MODE_CONDITIONED, -1)
}

/// `HasActiveModalAbility` (0x0066DD60, called at 0x0071C5F2) answers true when `VectorContains` (0x008663A0) finds the
/// id in the +0xF8 list: the mode condition passes, with no reason written.
#[test]
fn has_active_modal_ability_a_mode_switched_on_passes() {
    assert_eq!(mode_condition(&[MODE_OF_102]), (true, None));
}

/// Not in the list, an empty one included (0x008663D0, begin == end): false, and the condition fails with the mode's
/// reason (0x4BE85).
#[test]
fn has_active_modal_ability_a_mode_not_on_fails_with_the_mode_reason() {
    assert_eq!(mode_condition(&[]), (false, Some(crate::game::combat::REASON_MODE)));
    assert_eq!(mode_condition(&[7, 9]), (false, Some(crate::game::combat::REASON_MODE)));
}

/// The search walks every element (0x008663E4..0x008663E9): the mode found last of several, or among others, counts.
#[test]
fn has_active_modal_ability_finds_the_mode_anywhere_in_the_list() {
    assert_eq!(mode_condition(&[7, 9, MODE_OF_102]), (true, None));
    assert_eq!(mode_condition(&[7, MODE_OF_102, 9]), (true, None));
}

/// The whole dword is compared (`CMP dword ptr [ESI], ECX` at 0x008663E0): ids that share only the mode's low bits are
/// other modes.
#[test]
fn has_active_modal_ability_compares_the_whole_id() {
    assert_eq!(
        mode_condition(&[MODE_OF_102 | 0x100, MODE_OF_102 | 0x1_0000, MODE_OF_102 - 256]),
        (false, Some(crate::game::combat::REASON_MODE))
    );
}

/// `CCObject::RemoveInnateType2Effects` (0x0069B830) matches with `InvalidWordIs` (0x006953E0) asked 0: an innate type-2
/// effect already invalid is left listed, the valid one removed, and one of another type kept.
#[test]
fn remove_innate_type_2_effects_leaves_an_invalid_one() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let innate = |id: i32, kind: i32, invalid: bool| crate::game::effects::EffectData {
        id,
        kind,
        invalid,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    };
    w.get_mut(c).unwrap().effects = vec![
        innate(1, INTERACTIVE_EFFECT_TYPE, false),
        innate(2, INTERACTIVE_EFFECT_TYPE, true),
        innate(3, INTERACTIVE_EFFECT_TYPE + 1, false),
    ]
    .into();
    remove_innate_type_2_effects(&mut Functions::new(&mut w), c);
    // The ended one is listed invalid until the holder's update, beside the one that was invalid before.
    let valid: Vec<i32> = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(valid, [3]);
    assert_eq!(w.effect_poses, [(c, 1, false)], "the end ran for the valid one alone");
}

/// `SEffectsHolder::RemoveDeathEffects` (0x007A0D30) matches with `DurationTypeIs` (0x00695400) asked 6: the death-duration
/// effects go, those of every other duration type stay, in their order.
#[test]
fn remove_death_effects_takes_only_the_death_duration() {
    use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, DURATION_TEMPORARY, EffectData};
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let lasting = |id: i32, duration_type: i32| EffectData {
        id,
        kind: 1,
        duration_type,
        ..Default::default()
    };
    w.get_mut(c).unwrap().effects = vec![
        lasting(1, DURATION_DEATH),
        lasting(2, DURATION_TEMPORARY),
        lasting(3, DURATION_INNATE),
        lasting(4, DURATION_DEATH),
        lasting(5, 3),
    ]
    .into();
    Functions::new(&mut w).remove_death_effects(c);
    let left: Vec<i32> = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(left, [2, 3, 5]);
}

/// Fixture: the ids of [`AbilityRows`]' abi_base rows, in table order.
const ABILITY_ROW_IDS: [i32; 9] = [100, 101, 102, 110, 111, 112, 113, 114, 115];

/// `call` with the abilities' table at hand.
fn call_abi(world: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(world);
    f.data = Some(&AbilityRows);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// abi_base (table 1) and guitypes (table 111) for `FindPrereqRoot` (0x0062CD20): a line 12 -> 11 -> 10 (the root); 13 whose
/// prerequisite 99 has no row; 14 under 10 whose GUIType 7 has no guitypes row (so no record); 15 under 14; and a long line
/// 200..=225, each under the one before, 200 the root. Only GUIType 20 has a guitypes row.
struct PrereqLines;

impl crate::world::game::Data for PrereqLines {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 111 {
            return (column == "CombatTraining" && row == 20).then_some(0);
        }
        if table != 1 {
            return None;
        }
        let (gui, prereq) = match row {
            10 => (20, 0),
            11 => (20, 10),
            12 => (20, 11),
            13 => (20, 99),
            14 => (7, 10),
            15 => (20, 14),
            200 => (20, 0),
            201..=225 => (20, row - 1),
            _ => return None,
        };
        match column {
            "GUIType" => Some(gui),
            "PrereqAbility" => Some(prereq),
            _ => Some(0),
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// Fixture: abi_base (table 1) and guitypes (table 111) for `AbilityChains::AddNodeRecursive` (0x0062DB40) as `Build`
/// (0x0062E050) drives it. Each row is (id, AbilityType, UseType, GUIType, PrereqAbility). GUIType 20 has CombatTraining,
/// GUIType 5 and [`GUI_TYPE_HIDDEN`] have a guitypes row without it, GUIType 7 has none (so no GUI record).
struct ChainRows;

/// Fixture: the GUIType whose guitypes row has CombatTraining.
const TRAINED: i32 = 20;
/// Fixture: a GUIType with no guitypes row.
const NO_RECORD_GUI: i32 = 7;
/// Fixture: the first of a line of hidden rows 400..400+HIDDEN_RUN under root 399; its leaf is 400+HIDDEN_RUN.
const HIDDEN_RUN: i32 = 18;

const CHAIN_ROWS: &[(i32, i32, i32, i32, i32)] = &[
    // A line: 10 the root, 11 under it, 12 under 11.
    (10, 1, 1, TRAINED, 0),
    (11, 1, 1, TRAINED, 10),
    (12, 1, 1, TRAINED, 11),
    // A hidden row under 10, and 21 under it; a hidden root 22 and 23 under it.
    (20, 1, 1, GUI_TYPE_HIDDEN, 10),
    (21, 1, 1, TRAINED, 20),
    (22, 1, 1, GUI_TYPE_HIDDEN, 0),
    (23, 1, 1, TRAINED, 22),
    // Not in a tree: UseType 0 (30), and rows under parents not in one: UseType 0 (31 under 30), no record (33 under
    // 32), AbilityType 4 (35 under 34).
    (30, 1, 0, TRAINED, 0),
    (31, 1, 1, TRAINED, 30),
    (32, 1, 1, NO_RECORD_GUI, 0),
    (33, 1, 1, TRAINED, 32),
    (34, 4, 1, TRAINED, 0),
    (35, 1, 1, TRAINED, 34),
    // A parent of another type's tree (41 under the spell 40), and one with no row (42 under 99).
    (40, 2, 1, TRAINED, 0),
    (41, 1, 1, TRAINED, 40),
    (42, 1, 1, TRAINED, 99),
    // Loops: 50 and 51 under each other, 52 under itself, 53 under the loop.
    (50, 1, 1, TRAINED, 51),
    (51, 1, 1, TRAINED, 50),
    (52, 1, 1, TRAINED, 52),
    (53, 1, 1, TRAINED, 50),
    // A long line: 399 the root.
    (399, 1, 1, TRAINED, 0),
];

impl crate::world::game::Data for ChainRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 111 {
            return match (column, row) {
                ("CombatTraining", TRAINED) => Some(1),
                ("CombatTraining", 5) => Some(0),
                ("CombatTraining", r) if r == GUI_TYPE_HIDDEN => Some(0),
                _ => None,
            };
        }
        if table != 1 {
            return None;
        }
        let (kind, use_type, gui, prereq) = match row {
            r if (400..400 + HIDDEN_RUN).contains(&r) => (1, 1, GUI_TYPE_HIDDEN, r - 1),
            r if r == 400 + HIDDEN_RUN => (1, 1, TRAINED, r - 1),
            r => CHAIN_ROWS.iter().find(|c| c.0 == r).map(|c| (c.1, c.2, c.3, c.4))?,
        };
        Some(match column {
            "AbilityType" => kind,
            "UseType" => use_type,
            "GUIType" => gui,
            "PrereqAbility" => prereq,
            _ => 0,
        })
    }
    /// [`CHAIN_ROWS`] in order, then the hidden run and its leaf.
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == 1).then_some(CHAIN_ROWS.len() as i32 + HIDDEN_RUN + 1)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        if table != 1 || index < 0 {
            return None;
        }
        let listed = CHAIN_ROWS.len() as i32;
        if index < listed {
            return Some(CHAIN_ROWS[index as usize].0);
        }
        (index - listed <= HIDDEN_RUN).then_some(400 + index - listed)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The lowest combat-training rank (0 to 4, the skills 100100..=100103 giving 1 to 4) at which `IsAbilityAvailable`'s
/// test passes for a talent of these tables: its tree depth (+0x1F8, written by 0x0062DB40) when that is at most 4. The
/// creature has every prerequisite and no rank skill above the one asked.
fn rank_needed_in(d: &dyn crate::world::game::Data, ability: i32) -> Option<i32> {
    (0..=4).find(|&rank| {
        let has = |id: i32| match id {
            100_100..=100_103 => id - 100_099 == rank,
            _ => true,
        };
        ability_open(d, 100.0, has, |_| 0.0, ability)
    })
}

/// [`rank_needed_in`] of [`ChainRows`].
fn rank_needed(ability: i32) -> Option<i32> {
    rank_needed_in(&ChainRows, ability)
}

/// Fixture: an abi_base (table 1) read in the order given, for `AbilityChains::Build` (0x0062E050). Each row is (ID,
/// AbilityType, UseType, GUIType, PrereqAbility); a `None` cell is one the table's read (slot +0x38) answers false for. guitypes (111) as
/// [`ChainRows`]'.
struct Scan(&'static [(i32, i32, Option<i32>, Option<i32>, i32)]);

impl crate::world::game::Data for Scan {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        if table == 111 {
            return crate::world::game::Data::m2da_int(&ChainRows, table, column, row, file);
        }
        if table != 1 {
            return None;
        }
        let &(_, kind, use_type, gui, prereq) = self.0.iter().find(|r| r.0 == row)?;
        match column {
            "AbilityType" => Some(kind),
            "UseType" => use_type,
            "GUIType" => gui,
            "PrereqAbility" => Some(prereq),
            _ => Some(0),
        }
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == 1).then_some(self.0.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == 1)
            .then(|| self.0.get(usize::try_from(index).ok()?).map(|r| r.0))
            .flatten()
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A row with an ID above 0, UseType not 0, a GUI record and AbilityType 1 goes into the talents' tree
/// (0x0062E170..0x0062E1CC); with PrereqAbility 0 it hangs from the root, walked with depth 1 (0x0062E1DC), and a row
/// under it is 2.
#[test]
fn build_puts_a_qualifying_row_in_its_tree() {
    let d = Scan(&[(5, 1, Some(1), Some(TRAINED), 0), (6, 1, Some(1), Some(TRAINED), 5)]);
    assert_eq!(rank_needed_in(&d, 5), Some(1));
    assert_eq!(rank_needed_in(&d, 6), Some(2));
}

/// UseType 0 (0x0062E17F): no tree, depth 0, and the row under it is never reached either.
#[test]
fn build_leaves_out_a_row_with_use_type_0() {
    let d = Scan(&[(5, 1, Some(0), Some(TRAINED), 0), (6, 1, Some(1), Some(TRAINED), 5)]);
    assert_eq!(rank_needed_in(&d, 5), Some(0));
    assert_eq!(rank_needed_in(&d, 6), Some(0));
}

/// An ID not above 0 (`JLE` at 0x0062E178): no tree, and the row under it is never reached.
#[test]
fn build_leaves_out_a_row_whose_id_is_not_above_0() {
    let d = Scan(&[(-3, 1, Some(1), Some(TRAINED), 0), (6, 1, Some(1), Some(TRAINED), -3)]);
    assert_eq!(rank_needed_in(&d, -3), Some(0));
    assert_eq!(rank_needed_in(&d, 6), Some(0));
}

/// No GUI record (`Find` null, 0x0062E190; GUIType 7 has no guitypes row): no tree, so the row under it is never reached.
#[test]
fn build_leaves_out_a_row_without_a_gui_record() {
    let d = Scan(&[
        (5, 1, Some(1), Some(NO_RECORD_GUI), 0),
        (6, 1, Some(1), Some(TRAINED), 5),
    ]);
    assert_eq!(rank_needed_in(&d, 6), Some(0));
}

/// An AbilityType outside 1..=3 (0x0062E1A7): no tree, so the talent under it is never reached; 0 and 4 alike.
#[test]
fn build_leaves_out_a_row_of_another_ability_type() {
    for kind in [0, 4] {
        let d = Scan(match kind {
            0 => &[(5, 0, Some(1), Some(TRAINED), 0), (6, 1, Some(1), Some(TRAINED), 5)],
            _ => &[(5, 4, Some(1), Some(TRAINED), 0), (6, 1, Some(1), Some(TRAINED), 5)],
        });
        assert_eq!(rank_needed_in(&d, 6), Some(0), "AbilityType {kind}");
    }
}

/// The scan stops at the first row whose UseType or GUIType read answers false (0x0062E1B4, 0x0062E120): that row and every one
/// after it are in no tree, though they qualify; the rows before it are built.
#[test]
fn build_stops_at_the_first_row_that_does_not_read() {
    let d = Scan(&[
        (5, 1, Some(1), Some(TRAINED), 0),
        (6, 1, None, Some(TRAINED), 0),
        (7, 1, Some(1), Some(TRAINED), 0),
        (8, 1, Some(1), Some(TRAINED), 5),
    ]);
    assert_eq!(rank_needed_in(&d, 5), Some(1), "before the stop");
    assert_eq!(rank_needed_in(&d, 7), Some(0), "a root after it");
    assert_eq!(rank_needed_in(&d, 8), Some(0), "a row after it under a built one");
    let d = Scan(&[
        (5, 1, Some(1), Some(TRAINED), 0),
        (6, 1, Some(1), None, 0),
        (7, 1, Some(1), Some(TRAINED), 0),
    ]);
    assert_eq!(rank_needed_in(&d, 5), Some(1));
    assert_eq!(rank_needed_in(&d, 7), Some(0), "after an unread GUIType");
}

/// A row left out by the tests (`MOV BL, 0x1` at 0x0062E176 before them) does not stop the scan: the rows after it are
/// still built.
#[test]
fn build_reads_on_past_a_row_it_leaves_out() {
    let d = Scan(&[
        (4, 1, Some(0), Some(TRAINED), 0),
        (-3, 1, Some(1), Some(TRAINED), 0),
        (9, 1, Some(1), Some(NO_RECORD_GUI), 0),
        (8, 4, Some(1), Some(TRAINED), 0),
        (5, 1, Some(1), Some(TRAINED), 0),
        (6, 1, Some(1), Some(TRAINED), 5),
    ]);
    assert_eq!(rank_needed_in(&d, 5), Some(1));
    assert_eq!(rank_needed_in(&d, 6), Some(2));
}

/// Each AbilityType has its own tree (0x0062E1A9..0x0062E1CC, walked apart at 0x0062E1DC..0x0062E20A): a talent under a
/// skill (type 3) is never reached, while one under a talent is.
#[test]
fn build_keeps_each_ability_type_in_its_own_tree() {
    let d = Scan(&[
        (5, 3, Some(1), Some(TRAINED), 0),
        (6, 1, Some(1), Some(TRAINED), 5),
        (7, 1, Some(1), Some(TRAINED), 0),
        (8, 1, Some(1), Some(TRAINED), 7),
    ]);
    assert_eq!(rank_needed_in(&d, 6), Some(0));
    assert_eq!(rank_needed_in(&d, 8), Some(2));
}

/// A record whose PrereqAbility is 0 hangs from the type's root, which has no record and does not raise the depth
/// (0x0062DC3F), so it gets the 1 `Build` passes (0x0062E1DC).
#[test]
fn add_node_recursive_a_root_record_is_depth_1() {
    assert_eq!(rank_needed(10), Some(1));
}

/// A record's depth is its parent's plus 1 when the parent's GUIType is not 12 (0x0062DC64..0x0062DC69).
#[test]
fn add_node_recursive_a_shown_parent_adds_one() {
    assert_eq!(rank_needed(11), Some(2));
    assert_eq!(rank_needed(12), Some(3));
}

/// A GUIType 12 parent passes its own depth on unraised (0x0062DC67): 21 under the hidden 20 under 10 is 2, and 23 under
/// the hidden root 22 is 1.
#[test]
fn add_node_recursive_a_hidden_parent_adds_nothing() {
    assert_eq!(rank_needed(21), Some(2));
    assert_eq!(rank_needed(23), Some(1));
}

/// The recursion (0x0062DCAC) has no depth limit: the leaf under 18 hidden rows still counts their shown root, 399.
#[test]
fn add_node_recursive_counts_a_parent_any_number_of_rows_up() {
    assert_eq!(rank_needed(400 + HIDDEN_RUN), Some(2));
}

/// `Build` puts in no tree a record with UseType 0 (0x0062E17F), no GUI record (0x0062E182) or an AbilityType outside 1..=3
/// (0x0062E1A7); it and the records under it are never reached and keep the 0 `Ability::Ability` gives +0x1F8 (0x0075AF9B),
/// so any rank passes.
#[test]
fn add_node_recursive_a_record_outside_the_trees_and_its_children_stay_depth_0() {
    for ability in [30, 31, 33, 35] {
        assert_eq!(rank_needed(ability), Some(0), "ability {ability}");
    }
}

/// A record is attached only under a node of its own type's list whose id is its PrereqAbility (0x0062DBD1..0x0062DBE0):
/// a parent in another type's tree or with no row leaves it unreached, depth 0.
#[test]
fn add_node_recursive_a_parent_outside_its_tree_leaves_it_depth_0() {
    assert_eq!(rank_needed(41), Some(0));
    assert_eq!(rank_needed(42), Some(0));
}

/// A line that comes back on itself never reaches a PrereqAbility of 0, so the root's walk never reaches it: depth 0.
#[test]
fn add_node_recursive_a_looping_line_stays_depth_0() {
    for ability in [50, 51, 52, 53] {
        assert_eq!(rank_needed(ability), Some(0), "ability {ability}");
    }
}

/// The depth is what `IsAbilityAvailable` holds against the rank (0x0071BFA9..0x0071C057): a depth past every rank fails
/// at all of them, and a depth of 0 passes with no training at all.
#[test]
fn add_node_recursive_depth_is_what_the_rank_test_reads() {
    let has_none = |id: i32| !(100_100..=100_103).contains(&id);
    assert!(
        !ability_open(&ChainRows, 100.0, has_none, |_| 0.0, 10),
        "depth 1 with rank 0"
    );
    assert!(
        ability_open(&ChainRows, 100.0, has_none, |_| 0.0, 30),
        "depth 0 with rank 0"
    );
}

/// Fixture: abi_base (table 1) and guitypes (table 111) for `IsAbilityAvailable` (0x0071BEF0). Each row is (id,
/// AbilityType, GUIType, PrereqLevel, PrereqAbility, PrereqAttribute, PrereqAttValue), UseType 1 for each. guitypes:
/// GUIType 20 has CombatTraining, 5 a row without it, 7 no row (so no GUI record).
struct AvailableRows;

const AVAILABLE_ROWS: &[(i32, i32, i32, i32, i32, i32, i32)] = &[
    // A trained talent line: 1 the root (depth 1), 5 under it (2), 6 under 5 (3).
    (1, 1, 20, 0, 0, 0, 0),
    (5, 1, 20, 0, 1, 0, 0),
    (6, 1, 20, 0, 5, 0, 0),
    // A spell of the trained GUIType, its own tree's root (depth 1).
    (2, 2, 20, 0, 0, 0, 0),
    // A talent whose GUIType has no guitypes row, asking nothing else.
    (3, 1, 7, 0, 0, 0, 0),
    // A talent without combat training: level 3, ability 9 and attribute 1 at 12.
    (4, 1, 5, 3, 9, 1, 12),
    (9, 1, 5, 0, 0, 0, 0),
];

impl crate::world::game::Data for AvailableRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 111 {
            return match (column, row) {
                ("CombatTraining", 20) => Some(1),
                ("CombatTraining", 5) => Some(0),
                _ => None,
            };
        }
        if table != 1 {
            return None;
        }
        let r = AVAILABLE_ROWS.iter().find(|r| r.0 == row)?;
        Some(match column {
            "AbilityType" => r.1,
            "GUIType" => r.2,
            "PrereqLevel" => r.3,
            "PrereqAbility" => r.4,
            "PrereqAttribute" => r.5,
            "PrereqAttValue" => r.6,
            "UseType" => 1,
            _ => 0,
        })
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == 1).then_some(AVAILABLE_ROWS.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == 1)
            .then(|| AVAILABLE_ROWS.get(usize::try_from(index).ok()?).map(|r| r.0))
            .flatten()
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// [`AvailableRows`]' ability 4 for a creature at `level` holding `held`, attribute 1's base `base` (every other 0).
fn available_4(level: f32, held: &[i32], base: f32) -> bool {
    ability_open(
        &AvailableRows,
        level,
        |id| held.contains(&id),
        |a| if a == 1 { base } else { 0.0 },
        4,
    )
}

/// `GuiAbilityRecords::Find` (0x0062C730) null (`JZ` at 0x0071BF09) is FALSE: a row whose GUIType has no guitypes row, though
/// it asks nothing else and the creature holds every rank, and an ability with no row at all.
#[test]
fn is_ability_available_0x0071bef0_without_a_gui_record_is_false() {
    let all = |_: i32| true;
    assert!(!ability_open(&AvailableRows, 100.0, all, |_| 100.0, 3));
    assert!(!ability_open(&AvailableRows, 100.0, all, |_| 100.0, 99));
    assert!(
        ability_open(&AvailableRows, 100.0, all, |_| 100.0, 9),
        "a row with a record"
    );
}

/// The level (property 15) must be at least PrereqLevel (`SETGE` at 0x0071BF2F): 3 for ability 4 passes at 3, not below.
#[test]
fn is_ability_available_0x0071bef0_needs_the_prerequisite_level() {
    assert!(available_4(3.0, &[9], 12.0));
    assert!(available_4(10.0, &[9], 12.0));
    assert!(!available_4(2.0, &[9], 12.0));
}

/// A PrereqAbility other than 0 must be held (`HasAbility(id, 0)` 0x0071BEC0 at 0x0071BF49): ability 4 without 9 fails; a
/// PrereqAbility of 0 (ability 9) asks nothing.
#[test]
fn is_ability_available_0x0071bef0_needs_the_prerequisite_ability() {
    assert!(!available_4(3.0, &[], 12.0));
    assert!(!available_4(3.0, &[1, 5], 12.0), "other abilities do not stand in");
    assert!(ability_open(&AvailableRows, 0.0, |_| false, |_| 0.0, 9));
}

/// A PrereqAttribute other than 0 needs its base at least PrereqAttValue (FCOMP, `TEST AH, 0x41` at 0x0071BF99..0x0071BFA2):
/// 12 passes, just under it fails; another attribute's base does not count; a PrereqAttribute of 0 asks nothing.
#[test]
fn is_ability_available_0x0071bef0_needs_the_prerequisite_attributes_base() {
    assert!(available_4(3.0, &[9], 12.0));
    assert!(available_4(3.0, &[9], 13.0));
    assert!(!available_4(3.0, &[9], 11.5));
    assert!(!ability_open(
        &AvailableRows,
        3.0,
        |id| id == 9,
        |a| if a == 2 { 50.0 } else { 0.0 },
        4
    ));
    assert!(ability_open(&AvailableRows, 0.0, |_| false, |_| 0.0, 9));
}

/// A talent whose GUIType has CombatTraining needs its tree depth at most the rank (0x0071C024..0x0071C057): the highest of
/// 100103 (4), 100102 (3), 100101 (2), 100100 (1) held, else 0. Ability 6 is depth 3.
#[test]
fn is_ability_available_0x0071bef0_holds_a_trained_talents_depth_against_the_rank() {
    let with = |ranks: &'static [i32]| {
        ability_open(
            &AvailableRows,
            0.0,
            move |id| id == 5 || ranks.contains(&id),
            |_| 0.0,
            6,
        )
    };
    assert!(!with(&[]), "rank 0");
    assert!(!with(&[100_100, 100_101]), "rank 2");
    assert!(with(&[100_102]), "rank 3");
    assert!(with(&[100_100, 100_103]), "the highest held counts: rank 4");
    let root = |ranks: &'static [i32]| ability_open(&AvailableRows, 0.0, move |id| ranks.contains(&id), |_| 0.0, 1);
    assert!(!root(&[]), "a root is depth 1");
    assert!(root(&[100_100]));
}

/// The rank test is for a talent (`GetAbilityType` 1, 0x0071BFB9) of a GUIType with CombatTraining (0x0071C019) alone: the
/// spell 2 of the trained GUIType, a root of its tree, and the talent 9 whose GUIType has none pass with no rank.
#[test]
fn is_ability_available_0x0071bef0_skips_the_rank_for_another_type_or_gui_type() {
    let none = |_: i32| false;
    assert!(ability_open(&AvailableRows, 0.0, none, |_| 0.0, 2));
    assert!(ability_open(&AvailableRows, 0.0, none, |_| 0.0, 9));
}

/// Whether the creature already has the ability is not asked: one it holds answers by the same tests, passing and failing.
#[test]
fn is_ability_available_0x0071bef0_does_not_ask_whether_the_ability_is_held() {
    assert!(available_4(3.0, &[9, 4], 12.0));
    assert!(!available_4(2.0, &[9, 4], 12.0));
}

/// Fixture: abi_base rows (ID, UseType, GUIType, PrereqAbility, PrereqLevel), AbilityType 2 and every other column 0. guitypes
/// (table 0x6F) has a row for GUIType 20 with CombatTraining 1 and for 5 with CombatTraining 0, and none for any other.
struct RecordRows;

const RECORD_ROWS: &[(i32, i32, i32, i32, i32)] = &[
    (1, 1, 20, 0, 0),
    (2, 2, 20, 0, 0),
    (3, 3, 20, 0, 0),
    (4, 4, 20, 0, 0),
    (5, 0, 20, 0, 0),
    (6, -1, 20, 0, 0),
    (7, 5, 20, 0, 0),
    (8, 3, 5, 0, 0),
    (9, 3, 7, 0, 0),
    (10, 2, 20, 0, 0),
    (11, 2, 20, 10, 6),
    (12, 0, 20, 0, 0),
];

impl crate::world::game::Data for RecordRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 0x6F {
            return match (column, row) {
                ("CombatTraining", 20) => Some(1),
                ("CombatTraining", 5) => Some(0),
                _ => None,
            };
        }
        if table != 1 {
            return None;
        }
        let &(_, use_type, gui, prereq, level) = RECORD_ROWS.iter().find(|r| r.0 == row)?;
        // Row 12 has no UseType cell: the read answers false.
        if (column, row) == ("UseType", 12) {
            return None;
        }
        Some(match column {
            "AbilityType" => 2,
            "UseType" => use_type,
            "GUIType" => gui,
            "PrereqAbility" => prereq,
            "PrereqLevel" => level,
            _ => 0,
        })
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `GuiAbilityRecords::Find` (0x0062C730): an ability with no abi_base row has no record, since the first read
/// (AbilityType, 0x0062C84B) fails and the `JZ` at 0x0062C852 returns null.
#[test]
fn gui_ability_records_find_0x0062c730_no_row_no_record() {
    assert!(!gui_ability_record_exists(&RecordRows, 99));
    assert_eq!(gui_ability_record_use_type(&RecordRows, 99), None);
}

/// `GuiAbilityRecords::Find` (0x0062C730): a row whose GUIType has no guitypes row has no record. `CRules::GetBool(0x6f,
/// GUIType, CombatTraining)` fails at 0x0062CA43 and the `JZ` at 0x0062CA4A returns null.
#[test]
fn gui_ability_records_find_0x0062c730_gui_type_without_a_guitypes_row_no_record() {
    assert!(!gui_ability_record_exists(&RecordRows, 9));
    assert_eq!(gui_ability_record_use_type(&RecordRows, 9), None);
}

/// `GuiAbilityRecords::Find` (0x0062C730): a row whose GUIType has a guitypes row has a record (0x0062CCC4). Only the
/// GetBool's success counts, not CombatTraining's value: 0 makes a record as 1 does.
#[test]
fn gui_ability_records_find_0x0062c730_any_combat_training_makes_a_record() {
    assert!(gui_ability_record_exists(&RecordRows, 3), "CombatTraining 1");
    assert!(gui_ability_record_exists(&RecordRows, 8), "CombatTraining 0");
    assert_eq!(gui_ability_record_use_type(&RecordRows, 8), Some(3));
}

/// `GuiAbilityRecords::Find` (0x0062C730): a UseType of 1 to 4 is kept as the row has it (the store at 0x0062CC1F, the
/// `JBE` at 0x0062CC2B past the second).
#[test]
fn gui_ability_records_find_0x0062c730_keeps_a_use_type_of_one_to_four() {
    for (ability, use_type) in [(1, 1), (2, 2), (3, 3), (4, 4)] {
        assert_eq!(gui_ability_record_use_type(&RecordRows, ability), Some(use_type));
    }
}

/// `GuiAbilityRecords::Find` (0x0062C730): a UseType outside 1 to 4 becomes 1. UseType-1 is compared unsigned with 3
/// (0x0062CC25..0x0062CC2B), so 0 and -1 wrap above it, and 1 (EBX) is stored again at 0x0062CC35.
#[test]
fn gui_ability_records_find_0x0062c730_holds_another_use_type_to_one() {
    for ability in [5, 6, 7] {
        assert_eq!(
            gui_ability_record_use_type(&RecordRows, ability),
            Some(USE_TYPE_KEPT_IN_PLACE),
            "ability {ability}"
        );
    }
    assert_eq!(USE_TYPE_KEPT_IN_PLACE, 1);
}

/// `GuiAbilityRecords::Find` (0x0062C730): when `CRules::GetInt` answers false for a row's UseType (0x0062C86A), the `JZ`
/// at 0x0062C871 returns null: there is no record and so no record's UseType, not a 1 in its place.
#[test]
fn gui_ability_records_find_0x0062c730_use_type_that_does_not_read_no_record() {
    assert_eq!(gui_ability_record_use_type(&RecordRows, 12), None);
}

/// `GuiAbilityRecords::Find` (0x0062C730): the record's +0x168 PrereqAbility (0x0062CB12) and +0x178 PrereqLevel
/// (0x0062CB28) are the row's cells, as its readers see them: `FindPrereqRoot` (0x0062CD20) follows 11's PrereqAbility to
/// 10, and `IsAbilityAvailable` (0x0071BEF0) holds 11 to its PrereqLevel of 6.
#[test]
fn gui_ability_records_find_0x0062c730_record_fields_are_the_rows() {
    assert_eq!(prereq_root(&RecordRows, 11, 20), 10);
    let has = |id: i32| id == 10;
    assert!(ability_open(&RecordRows, 6.0, has, |_| 0.0, 11));
    assert!(!ability_open(&RecordRows, 5.0, has, |_| 0.0, 11));
}

/// An ability `Find` (0x0062C730) has no record for is answered itself, whatever the steps (0x0062CD30).
#[test]
fn prereq_root_of_an_ability_without_a_record_is_itself() {
    assert_eq!(prereq_root(&PrereqLines, 99, 20), 99);
    assert_eq!(prereq_root(&PrereqLines, 99, 0), 99);
}

/// No steps: the ability itself, its prerequisite not followed (0x0062CD38).
#[test]
fn prereq_root_with_no_steps_is_the_ability() {
    assert_eq!(prereq_root(&PrereqLines, 12, 0), 12);
}

/// A record whose PrereqAbility (+0x168) is 0 is its own root (0x0062CD4B).
#[test]
fn prereq_root_of_an_ability_without_a_prerequisite_is_itself() {
    assert_eq!(prereq_root(&PrereqLines, 10, 20), 10);
}

/// With steps enough the line is followed to the ability whose PrereqAbility is 0.
#[test]
fn prereq_root_follows_the_line_to_its_root() {
    assert_eq!(prereq_root(&PrereqLines, 12, 20), 10);
    assert_eq!(prereq_root(&PrereqLines, 12, 2), 10);
}

/// Each prerequisite followed takes a step (0x0062CD4F); out of steps, the last id reached is answered, though it has a
/// prerequisite of its own.
#[test]
fn prereq_root_out_of_steps_answers_the_last_id_reached() {
    assert_eq!(prereq_root(&PrereqLines, 12, 1), 11);
}

/// A prerequisite with no record ends the line at that prerequisite, not at the ability before it (0x0062CD62).
#[test]
fn prereq_root_stops_at_a_prerequisite_without_a_record() {
    assert_eq!(prereq_root(&PrereqLines, 13, 20), 99);
    assert_eq!(prereq_root(&PrereqLines, 15, 20), 14);
}

/// An abi_base row whose GUIType has no guitypes row has no record (`Find`'s `CRules::GetBool(0x6f, ...)` fails): its
/// prerequisite is not followed.
#[test]
fn prereq_root_does_not_follow_a_row_whose_gui_type_has_no_guitypes_row() {
    assert_eq!(prereq_root(&PrereqLines, 14, 20), 14);
}

/// `GuiFSCommand::FirstPrereqOf` (0x00715F70) asks with 20 steps: a line longer than that answers the id 20 steps up.
#[test]
fn prereq_root_with_first_prereq_of_steps_stops_a_long_line_short() {
    assert_eq!(prereq_root(&PrereqLines, 225, 20), 205);
    assert_eq!(prereq_root(&PrereqLines, 220, 20), 200);
}

/// The class condition as 0x0071C310 reads: each class's own bit, its own string, and only the three classes.
#[test]
fn class_condition_refuses_each_class_by_its_own_bit() {
    assert_eq!(class_refusal(1, 0x200), Some(383_167));
    assert_eq!(class_refusal(2, 0x800), Some(383_168));
    assert_eq!(class_refusal(3, 0x200), Some(383_169));
    assert_eq!(class_refusal(1, 0x800), None);
    assert_eq!(class_refusal(2, 0x200), None);
    assert_eq!(class_refusal(3, 0x400), None);
    assert_eq!(class_refusal(4, 0x200), None);
}

/// IsMoving (0x00666550): a creature is moving when its mover's state (+0xB20) is not 0 (0x0066658D), a move command or not.
#[test]
fn is_moving_reads_the_movers_state_not_the_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(c)]), [I(0)]);
    w.moving.insert(c);
    assert_eq!(
        call(&mut w, c, IS_MOVING, &[O(c)]),
        [I(1)],
        "following, fleeing or turning in place"
    );
    w.moving.clear();
    w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::MOVE_TO_LOCATION,
        ..Default::default()
    });
    assert_eq!(
        call(&mut w, c, IS_MOVING, &[O(c)]),
        [I(0)],
        "a move command alone is not the state"
    );
}

/// IsMoving (0x00666550): anything `GetCreatureById` (0x005D58C0) does not find a creature for answers 0 (the JZ at
/// 0x00666589 leaves ESI's 0), even with its id among the movers.
#[test]
fn is_moving_answers_0_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.moving.insert(p);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(p)]), [I(0)], "a placeable");
    w.moving.insert(OBJECT_INVALID);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(OBJECT_INVALID)]), [I(0)], "no object");
    w.moving.insert(9_999);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(9_999)]), [I(0)], "an id with no object");
}

/// IsMoving (0x00666550): one object popped (0x00666563) and one int pushed (0x0066659F); what lies beneath is kept.
#[test]
fn is_moving_pops_one_object_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.moving.insert(c);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(c)),
            Op::Action {
                command: IS_MOVING,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(7), I(1)]);
}

/// `CharGen_ClearAbilityList` (0x0066A0D0 -> `ForScript_CharGen_ClearAbilityList` 0x0071F160): kind 1 to 3 empties that type's vector
/// by `RemoveAbility` (0x0071EF00, the call at 0x0071F1D0), kind 0 the vectors of 1 to 3 (the item vector's skipped, 0x0071F18B),
/// any other kind none; a member's survival is worked out again (0x0071F002), as with the script's RemoveAbility.
#[test]
fn chargen_clear_ability_list_removes_each_ability_of_the_vectors() {
    let mut w = World::default();
    let c = creature(&mut w);
    let give = |w: &mut World| {
        for a in [100, 101, 102] {
            w.get_mut(c).unwrap().abilities.add_ability(a);
        }
    };
    let left = |w: &World| -> Vec<i32> { w.get(c).unwrap().abilities.iter().copied().collect() };
    give(&mut w);
    call_abi(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(c), I(4)]);
    assert_eq!(left(&w), [100, 101, 102], "a kind past 3 has no vector");
    call_abi(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(c), I(2)]);
    assert_eq!(left(&w), [100, 102]);
    call_abi(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(c), I(1)]);
    assert_eq!(left(&w), [102]);
    give(&mut w);
    call_abi(&mut w, CHAR_GEN_CLEAR_ABILITY_LIST, &[O(c)]);
    assert_eq!(
        left(&w),
        [102],
        "kind 0: the talents', spells' and skills' vectors, not the items'"
    );
}

/// A creature with the party's per-member data and level 3 (property 15), so that ability 100 of [`AbilityRows`] (PrereqLevel
/// 3, PrereqAttribute 1, PrereqAttValue 12) waits on its attribute 1 alone; that attribute's base set to `base`.
fn attribute_prerequisite_creature(w: &mut World, base: f32) -> u32 {
    let c = creature(w);
    w.interface.quickbars.insert(c, Default::default());
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(15), F(3.0), I(BASE)]);
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(base), I(BASE)]);
    c
}

/// `CCCreature::GetAttributeBase` (0x0071A230) answers the attribute's base (the mirror entry's +0x58, 0x0071A261), not its
/// total: IsAbilityAvailable (0x0071BEF0) does not count a modifier. A base of 10 raised to a total of 15 stays short of 12; a
/// base of 12 lowered to a total of 7 passes.
#[test]
fn get_attribute_base_0x0071a230_reads_the_base_not_the_total() {
    use crate::world::properties::MODIFIER;
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 10.0);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(5.0), I(MODIFIER)]);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(1), I(TOTAL)]),
        [I(15)]
    );
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
        [I(0)],
        "base 10, total 15"
    );
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(12.0), I(BASE)]);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(-5.0), I(MODIFIER)]);
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
        [I(1)],
        "base 12, total 7"
    );
}

/// IsAbilityAvailable (0x0071BEF0) compares `GetAttributeBase` (0x0071A230) with PrereqAttValue: below it the ability is not
/// available, at or above it the attribute test passes.
#[test]
fn get_attribute_base_0x0071a230_is_compared_with_the_prerequisite_value() {
    for (base, available) in [(11.0, 0), (12.0, 1), (13.0, 1)] {
        let mut w = World::default();
        let c = attribute_prerequisite_creature(&mut w, base);
        assert_eq!(
            call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
            [I(available)],
            "base {base}"
        );
    }
}

/// `GetAttributeBase` (0x0071A230) is indexed by the attribute PrereqAttribute names (1 for ability 100): another
/// attribute's base, however high, does not pass it.
#[test]
fn get_attribute_base_0x0071a230_reads_the_attribute_the_prerequisite_names() {
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 0.0);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(2), F(20.0), I(BASE)]);
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
        [I(0)],
        "attribute 2 at 20"
    );
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(12.0), I(BASE)]);
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
        [I(1)],
        "attribute 1 at 12"
    );
}

#[test]
fn abilities_available_counted_removed_and_conditioned() {
    let mut w = World::default();
    let c = creature(&mut w);
    // The party's per-member data, which a pool member has and IsAbilityAvailable asks for.
    w.interface.quickbars.insert(c, Default::default());
    // IsAbilityAvailable: level 3 and STR 12 for 100; 100 had for 101; a row needed.
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(0)]);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(15), F(3.0), I(BASE)]);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(0)]);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(12.0), I(BASE)]);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(1)]);
    let kept = w.interface.quickbars.remove(&c).unwrap();
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]),
        [I(0)],
        "no party data (0x0069FE20)"
    );
    w.interface.quickbars.insert(c, kept);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(101)]), [I(0)]);
    w.get_mut(c).unwrap().abilities.extend([100, 101, 102, 103]);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(101)]), [I(1)]);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(103)]), [I(0)]);
    assert_eq!(
        call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(OBJECT_INVALID), I(100)]),
        [I(0)]
    );
    // GetAbilityCount: no row, no list; another type counts the talents.
    let count = |w: &mut World, kind, gui| call_abi(w, GET_ABILITY_COUNT, &[O(c), I(kind), I(gui)]);
    assert_eq!(count(&mut w, 0, 0), [I(3)]);
    assert_eq!(count(&mut w, 1, 0), [I(1)]);
    assert_eq!(count(&mut w, 4, 0), [I(1)]);
    assert_eq!(count(&mut w, 9, 0), [I(1)]);
    assert_eq!(count(&mut w, 0, 6), [I(1)]);
    // CanUseConditionedAbility: melee and shield come to shield's answer, none held.
    let can = |w: &mut World, ability, asked| call_abi(w, CAN_USE_CONDITIONED_ABILITY, &[O(c), I(ability), I(asked)]);
    assert_eq!(can(&mut w, 100, -1), [I(0)]);
    assert_eq!(can(&mut w, 100, 0x1), [I(1)]);
    assert_eq!(can(&mut w, 100, 0x4), [I(1)]);
    // A rogue may not use the warrior's or mage's; a mage may.
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(27), F(3.0), I(BASE)]);
    assert_eq!(can(&mut w, 101, -1), [I(0)]);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(27), F(2.0), I(BASE)]);
    assert_eq!(can(&mut w, 101, -1), [I(1)]);
    // The mode's modal ability on.
    assert_eq!(can(&mut w, 102, -1), [I(0)]);
    w.get_mut(c).unwrap().creature.modal.push(200);
    assert_eq!(can(&mut w, 102, -1), [I(1)]);
    assert_eq!(
        call_abi(&mut w, CAN_USE_CONDITIONED_ABILITY, &[O(OBJECT_INVALID), I(103), I(-1)]),
        [I(0)]
    );
    // GetConditionedAbilities: the modes on whose asked conditions fail now; 200 has no row, so none.
    w.get_mut(c).unwrap().creature.modal.push(115);
    let off = |w: &mut World, o, asked| call_abi(w, GET_CONDITIONED_ABILITIES, &[O(o), I(asked)]);
    assert_eq!(
        off(&mut w, c, 0xC7),
        [Value::array(INTS, vec![I(115)])],
        "no bow in the main hand"
    );
    assert_eq!(
        off(&mut w, c, 0x1),
        [Value::array(INTS, vec![])],
        "the ranged bit not asked"
    );
    assert_eq!(off(&mut w, OBJECT_INVALID, 0xC7), [Value::array(INTS, vec![])]);
    w.get_mut(c).unwrap().creature.modal.retain(|&a| a != 115);
    // The combat-training rank: skills 100100 to 100103 give 1 to 4; a talent of depth d (a root 1) needs a rank of at least d.
    let mut w2 = World::default();
    let t = creature(&mut w2);
    w2.interface.quickbars.insert(t, Default::default());
    let avail = |w: &mut World, ability| call_abi(w, IS_ABILITY_AVAILABLE, &[O(t), I(ability)]);
    assert_eq!(avail(&mut w2, 110), [I(0)], "a root is depth 1: rank 0 is too low");
    assert_eq!(avail(&mut w2, 113), [I(0)], "its prerequisite 110 is not had");
    w2.get_mut(t).unwrap().abilities.extend([110, 111]);
    assert_eq!(avail(&mut w2, 113), [I(1)], "no combat training in its GUI type");
    w2.get_mut(t).unwrap().abilities.add_ability(100_100);
    assert_eq!(avail(&mut w2, 110), [I(1)], "rank 1");
    assert_eq!(avail(&mut w2, 111), [I(0)], "depth 2 with rank 1");
    w2.get_mut(t).unwrap().abilities.add_ability(100_101);
    assert_eq!(avail(&mut w2, 111), [I(1)], "rank 2");
    assert_eq!(avail(&mut w2, 112), [I(0)], "depth 3 with rank 2");
    w2.get_mut(t).unwrap().abilities.add_ability(100_102);
    assert_eq!(avail(&mut w2, 112), [I(1)], "rank 3");
    // The appearance group (0x100): Condition_AppGroup & the appearance row's group, non-zero.
    let group = |w: &mut World| call_abi(w, CAN_USE_CONDITIONED_ABILITY, &[O(t), I(114), I(0x100)]);
    assert_eq!(group(&mut w2), [I(0)], "row 0: group 0");
    w2.get_mut(t).unwrap().appearance = 5;
    assert_eq!(group(&mut w2), [I(1)], "row 5: group 2");
    // RemoveAbility: an item ability and one with no row are kept.
    for a in [102, 103, 101] {
        call_abi(&mut w, REMOVE_ABILITY, &[O(c), I(a)]);
    }
    let mut left: Vec<i32> = w.get(c).unwrap().abilities.iter().copied().collect();
    left.sort_unstable();
    assert_eq!(left, [100, 102, 103]);
    // GetCreaturePropertyType: the store's class; 0 for a property it has not, or no creature.
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let kind = |w: &mut World, o, property| call_abi(w, GET_CREATURE_PROPERTY_TYPE, &[O(o), I(property)]);
    assert_eq!(kind(&mut w, c, 1), [I(1)]);
    assert_eq!(kind(&mut w, c, 15), [I(2)]);
    assert_eq!(kind(&mut w, c, 7), [I(3)]);
    assert_eq!(kind(&mut w, c, 99), [I(0)]);
    assert_eq!(kind(&mut w, p, 7), [I(0)]);
}

/// GetCreatureGoreLevel (0x0065D5D0) reads the gore option through the bool attribute getter 0x00838210 (`MOV AL, [ECX+0xC]`):
/// with the option off a creature's gore answers 0.0, with it on its own gore, and the read changes neither the option nor
/// the creature's gore.
#[test]
fn the_gore_option_off_answers_no_gore_and_the_read_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(0.5)]);
    assert!(w.interface.show_gore, "on by default, as the game's");
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.5)]);
    w.interface.show_gore = false;
    for _ in 0..2 {
        assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.0)]);
    }
    assert!(!w.interface.show_gore);
    assert_eq!(w.get(c).unwrap().gore, 0.5, "the creature keeps its gore");
    w.interface.show_gore = true;
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.5)]);
}

/// GetCreatureGoreLevel (0x0065D5D0): a top cell that is no object fails the command (StackPopObject fails, -639 at
/// 0x0065D5E7) before anything is pushed.
#[test]
fn getcreaturegorelevel_0x0065d5d0_fails_without_an_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(3)),
        Op::Action {
            command: GET_CREATURE_GORE_LEVEL,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
}

/// GetCreatureGoreLevel (0x0065D5D0): anything GetCreatureById does not answer (no object, a placeable) gets the 0.0 stored
/// at 0x0065D5F9, pushed as a float, gore option on or not.
#[test]
fn getcreaturegorelevel_0x0065d5d0_answers_0_for_anything_but_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().gore = 0.5;
    assert!(w.interface.show_gore);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(p)]), [F(0.0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(OBJECT_INVALID)]), [F(0.0)]);
}

/// GetCreatureGoreLevel (0x0065D5D0): with ShowGore on, a creature answers its appearance's gore (+0x180, FLD at 0x0074853F)
/// as SetCreatureGoreLevel stored it, one value per creature.
#[test]
fn getcreaturegorelevel_0x0065d5d0_answers_each_creatures_own_gore() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(0.25)]);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(d), F(0.75)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.25)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(d)]), [F(0.75)]);
}

#[test]
fn appearance_gender_race_gore_and_death_effect() {
    let mut w = World::default();
    let c = creature(&mut w);
    // PlayAdditiveAnimation(oTarget, 103, FALSE), as effect_damage_h calls it on a hit.
    assert!(call(&mut w, c, PLAY_ADDITIVE_ANIMATION, &[O(c), I(103), I(0)]).is_empty());
    assert_eq!(w.additive_animations, [(c, 103, false)]);
    w.additive_animations.clear();
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    // SetAppearanceType: -1 or a row above 0, its low 16 bits.
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(42), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(42)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(0), I(0)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(-2), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(42)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(-1), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(0)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(7), I(1)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(65536 + 9), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(9)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(-1), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(7)]);
    // A placeable's row; -1 for a waypoint or nothing; no change but a creature's.
    w.get_mut(p).unwrap().appearance = 3;
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(p), I(5), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(p)]), [I(3)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(wp)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(OBJECT_INVALID)]), [I(-1)]);
    // Gender and race: -1 but for a creature; the race set on a creature alone.
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(p)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(OBJECT_INVALID)]), [I(-1)]);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(p), I(2)]);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(2)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(p)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(2)]);
    // Gore: within 0 and 1, a creature's.
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(2.5)]);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(p), F(0.5)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(1.0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(p)]), [F(0.0)]);
    // HasDeathEffect: a valid death effect held, not death by health alone.
    w.set_dead_for_test(c, true);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(0)]);
    let death = crate::game::effects::EffectData {
        duration_type: 6,
        ..Default::default()
    };
    w.get_mut(c).unwrap().effects.push(death.clone());
    w.get_mut(p).unwrap().effects.push(death);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(1)]);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(p), I(0)]), [I(0)]);
    // A first int above 0 also needs the top effect's flag 3 (`HasTopDeathEffect(requireFlag3)` 0x0079F4A0, 0x00668B89).
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    let mut marks = vec![0; crate::game::effects::death::DEATH_RAISED_MARK + 1];
    marks[crate::game::effects::death::DEATH_RAISED_MARK] = 1;
    w.get_mut(c).unwrap().effects[0].marks = marks;
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(1)]);
    w.get_mut(c).unwrap().effects[0].invalid = true;
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    // Revived (health from 0 to above 0, as the scripts' resurrection sets it): the death effect
    // goes (0x006BC4B0's revive branch, the holder's slot 0x54), so it is no longer dying.
    w.get_mut(c).unwrap().effects[0].invalid = false;
    w.set_dead_for_test(c, true);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(1)]);
    // SetCreatureProperty (0x00669890) notifies the health change; SetMaxHealth's own SetCurrent (0x0079C8D0) does not, so it is not the revive.
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_CREATURE_PROPERTY,
        &[
            O(c),
            I(crate::game::combat::HEALTH),
            F(HEALED),
            I(crate::world::properties::CURRENT),
        ],
    );
    assert!(!w.creature_dead(c));
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    assert!(w.get(c).unwrap().effects.iter().all(|e| e.invalid));
}

#[test]
fn health_and_mana() {
    let mut w = World::default();
    let c = creature(&mut w);
    // GetHealth of nothing is -1; a creature's health 1 before anything sets it (its Min).
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(OBJECT_INVALID)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(1)]);
    // SetMaxHealth sets the current, not the maximum (0x006AB5B0): within the total.
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(30)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(30)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]), [I(50)]);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(HEALTH), I(TOTAL)]),
        [I(50)]
    );
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(80)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(50)]);
    // The value's low 16 bits, sign-extended.
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(65536 + 20)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(20)]);
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(10.0), I(CURRENT)],
    );
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(30)]);
    // GetCreatureProperty (game.rs) reads the same.
    assert_eq!(
        call(&mut w, c, GET_CREATURE_PROPERTY, &[O(c), I(HEALTH), I(CURRENT)]),
        [F(30.0)]
    );
    // GetCreatureAttribute: -1 for a value type outside 1 to 4.
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(HEALTH), I(5)]),
        [I(-1)]
    );
    // No current below 0.
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-100.0), I(CURRENT)],
    );
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(0)]);
    // Mana is held to its total: 0 before a maximum is given; stamina is the same property.
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(15)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(10.0), I(BASE)],
    );
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(15)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(10)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(10)]);
}

#[test]
fn health_of_placeables_waypoints_and_the_rest() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    // A placeable's maximum is SetMaxHealth's, its health left as it is.
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(70)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]), [I(70)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    // A waypoint's health is 1, its maximum -1; an item's both -1.
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(wp)]), [I(1)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(wp)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(item)]), [I(-1)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(item), I(5)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(item)]), [I(-1)]);
    // Mana, stamina and the attributes are a creature's: -1 for anything else.
    for command in [238, 240, 242, 244] {
        assert_eq!(call(&mut w, c, command, &[O(p)]), [I(-1)]);
        assert_eq!(call(&mut w, c, command, &[O(OBJECT_INVALID)]), [I(-1)]);
    }
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(p), I(HEALTH), I(TOTAL)]),
        [I(-1)]
    );
    call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(p), I(40)]);
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(p), I(40)]);
    assert!(w.get(p).unwrap().properties.is_empty());
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) pops its object and its integer (0x0065A33D, 0x0065A35C) and pushes nothing,
/// whatever the object is: a creature, a placeable, another kind, or none.
#[test]
fn set_max_health_0x0065a330_takes_its_two_arguments_and_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    for o in [c, p, item, OBJECT_INVALID] {
        assert!(call(&mut w, c, SET_MAX_HEALTH, &[O(o), I(7)]).is_empty(), "object {o}");
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) hands the object its integer's low 16 bits, sign-extended (the MOVSX at
/// 0x0065A378): read back from a placeable, whose slot stores it as given (0x00750F70).
#[test]
fn set_max_health_0x0065a330_passes_the_low_sixteen_bits_sign_extended() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for (given, kept) in [
        (65536 + 20, 20),
        (32767, 32767),
        (32768, -32768),
        (65535, -1),
        (-65536 - 3, -3),
    ] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(given)]);
        assert_eq!(
            call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]),
            [I(kept)],
            "given {given}"
        );
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on a creature is `CCCreature::SetHealth` (0x006AB5B0): the health's current
/// set within its minimum and its total (the depletable's SetCurrent, 0x0079C8D0), the base and the total as they were.
#[test]
fn set_max_health_0x0065a330_sets_a_creatures_current_health_within_its_total() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
    for (given, current) in [(30, 30), (80, 50), (50, 50), (-5, 0), (1, 1)] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(given)]);
        assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(current)], "given {given}");
        assert_eq!(
            call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]),
            [I(50)],
            "the maximum, given {given}"
        );
        assert_eq!(
            w.get(c).unwrap().properties.get(&(HEALTH, BASE)),
            Some(&50.0),
            "the base, given {given}"
        );
    }
}

/// A creature for the `CCCreature::SetHealth` tests, its health's base given; and the rows (none: the built-in ones).
fn creature_with_health_base(w: &mut World, base: f32) -> (u32, crate::world::properties::Rows) {
    let c = creature(w);
    call(
        w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(base), I(crate::world::properties::BASE)],
    );
    (c, crate::world::properties::Rows::default())
}

/// The creature's health property's value of the kind given.
fn health_value(w: &World, rows: &crate::world::properties::Rows, c: u32, kind: i32) -> f32 {
    crate::world::properties::get(rows, w.get(c).unwrap(), HEALTH, kind)
}

/// `CCCreature::SetHealth` (0x006AB5B0): the value, made a float (FILD at 0x006AB5C2), is the health's current through its
/// own SetCurrent (slot +0x2C, 0x006AB612): within the total it is stored as given, and GetHealth reads it back.
#[test]
fn set_health_0x006ab5b0_stores_the_value_as_the_current_health() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    for value in [30, 1, 50, 0, 17] {
        super::set_health(&mut w, &rows, c, value);
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::CURRENT),
            value as f32,
            "value {value}"
        );
        assert_eq!(w.health_of(c), value, "GetHealth, value {value}");
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0): the depletable's SetCurrent (0x0079C8D0) holds a value above the total to the total.
#[test]
fn set_health_0x006ab5b0_holds_a_value_above_the_total_to_the_total() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    for value in [51, 80, 32767] {
        super::set_health(&mut w, &rows, c, value);
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::CURRENT),
            50.0,
            "value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0): a negative value is held to the minimum (+0x78), 0, by SetCurrent (0x0079C8D0).
#[test]
fn set_health_0x006ab5b0_holds_a_negative_value_to_zero() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    for value in [-1, -5, -32768] {
        super::set_health(&mut w, &rows, c, 20);
        super::set_health(&mut w, &rows, c, value);
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::CURRENT),
            0.0,
            "value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0) on an immortal creature: its health's minimum is 1 (`Engine_SetImmortal`), so
/// SetCurrent (0x0079C8D0) holds 0 and below to 1, and a value above it is stored as given.
#[test]
fn set_health_0x006ab5b0_holds_an_immortal_creature_to_one() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    w.get_mut(c)
        .unwrap()
        .state
        .insert(crate::world::creature::immortal::HEALTH_MINIMUM, 1);
    for (value, current) in [(0, 1.0), (-10, 1.0), (1, 1.0), (12, 12.0)] {
        super::set_health(&mut w, &rows, c, value);
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::CURRENT),
            current,
            "value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0) calls the property's slot +0x2C alone (0x006AB612): its base, modifier and total
/// (the maximum) stay as they were, whatever the value.
#[test]
fn set_health_0x006ab5b0_leaves_the_base_modifier_and_total() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(5.0), I(crate::world::properties::MODIFIER)],
    );
    let total = health_value(&w, &rows, c, crate::world::properties::TOTAL);
    for value in [10, 0, 100, -3] {
        super::set_health(&mut w, &rows, c, value);
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::BASE),
            50.0,
            "base, value {value}"
        );
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::MODIFIER),
            5.0,
            "modifier, value {value}"
        );
        assert_eq!(
            health_value(&w, &rows, c, crate::world::properties::TOTAL),
            total,
            "total, value {value}"
        );
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0) raises no health change (no CCCreatureStats::SetCurrent, no NotifyPropertyChanged):
/// health set to 0 applies no death effect, and set above 0 again on a creature holding one does not take it away.
#[test]
fn set_health_0x006ab5b0_raises_no_health_change_so_zero_is_no_death() {
    let mut w = World::default();
    let (c, rows) = creature_with_health_base(&mut w, 50.0);
    super::set_health(&mut w, &rows, c, 20);
    super::set_health(&mut w, &rows, c, 0);
    assert_eq!(w.health_of(c), 0);
    assert!(w.get(c).unwrap().effects.is_empty(), "no death effect");
    let death = crate::game::effects::EffectData {
        duration_type: 6,
        ..Default::default()
    };
    w.get_mut(c).unwrap().effects.push(death);
    super::set_health(&mut w, &rows, c, 30);
    assert_eq!(w.health_of(c), 30);
    assert_eq!(w.get(c).unwrap().effects.len(), 1, "no revive: the death effect stays");
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on a placeable is `CCPlaceable::SetMaxHealth` (0x00750F70): one store of the
/// maximum (+0x670), replaced by each call; the health (+0x66C) is not touched, a maximum below it included.
#[test]
fn set_max_health_0x0065a330_stores_a_placeables_maximum_and_leaves_its_health() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("health", 40);
    for maximum in [70, 10, 0, -4] {
        call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(maximum)]);
        assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]), [I(maximum)]);
        assert_eq!(
            call(&mut w, c, GET_HEALTH, &[O(p)]),
            [I(40)],
            "the health, maximum {maximum}"
        );
    }
    assert!(w.get(p).unwrap().properties.is_empty(), "no creature property made");
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) on any other kind of object calls the plain CCObject's slot +0x12C,
/// `Stub::NoOp_4` (0x00455850, a bare `RET 0x4`): nothing is kept, and its health and maximum read as before.
#[test]
fn set_max_health_0x0065a330_does_nothing_to_an_object_that_is_no_creature_or_placeable() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for (kind, health) in [
        (ObjectType::Item, -1),
        (ObjectType::Trigger, -1),
        (ObjectType::Waypoint, 1),
    ] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        call(&mut w, c, SET_MAX_HEALTH, &[O(o), I(5)]);
        assert_eq!(call(&mut w, c, GET_HEALTH, &[O(o)]), [I(health)], "{kind:?}");
        assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(o)]), [I(-1)], "{kind:?}");
        let o = w.get(o).unwrap();
        assert!(o.properties.is_empty(), "{kind:?}");
        assert!(!o.state.contains_key(crate::world::objects::MAX_HEALTH), "{kind:?}");
    }
}

/// `ScriptCommand::SETMAXHEALTH` (0x0065A330) with an id that names no object (`GetObjectById` null, the JZ at 0x0065A376)
/// writes nothing and still completes: the objects that are there keep their health and maximum.
#[test]
fn set_max_health_0x0065a330_of_no_object_writes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(30)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(70)]);
    assert!(call(&mut w, c, SET_MAX_HEALTH, &[O(OBJECT_INVALID), I(9)]).is_empty());
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(30)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]), [I(50)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(p)]), [I(70)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
}

/// IsDead (237) is GetHealth (233) at or below 0 for every kind of object (0x0065A3A0 and
/// 0x0065A1E0 call the same slot +0x120); an invalid object is not dead.
#[test]
fn is_dead_and_get_health_agree() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let check = |w: &mut World, o: u32| {
        let health = call(w, c, GET_HEALTH, &[O(o)]);
        let Value::Int(h) = health[0] else { panic!() };
        assert_eq!(
            call(w, c, IS_DEAD, &[O(o)]),
            [I((h <= 0).into())],
            "object {o}, health {h}"
        );
        h
    };
    // A creature before anything sets its health (1): alive; 0.4 truncates to 0: dead.
    assert_eq!(check(&mut w, c), 1);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.4);
    w.get_mut(c).unwrap().properties.insert((HEALTH, BASE), 50.0);
    assert_eq!(check(&mut w, c), 0);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(1)]);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 12.0);
    assert_eq!(check(&mut w, c), 12);
    // A placeable: its health (none set, 0); a waypoint 1; an item -1; no object -1, not dead.
    assert_eq!(check(&mut w, p), 0);
    w.get_mut(p).unwrap().state.insert("health", 30);
    assert_eq!(check(&mut w, p), 30);
    assert_eq!(check(&mut w, wp), 1);
    assert_eq!(check(&mut w, item), -1);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(OBJECT_INVALID)]), [I(0)]);
    assert!(!w.creature_dead(c) && !w.creature_dead(item) && w.is_dead(item));
}

/// GetHealth (0x0065A1E0) pops its one object (0x0065A1EB) and pushes one int (0x0065A229): the stack holds the
/// answer alone.
#[test]
fn get_health_pops_its_object_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let stack = call(&mut w, c, GET_HEALTH, &[O(c)]);
    assert_eq!(stack.len(), 1);
    assert!(matches!(stack[0], Value::Int(_)));
}

/// GetHealth (0x0065A1E0): an id naming no object keeps the handler's -1 (`OR ESI, 0xffffffff` at 0x0065A208,
/// GetObjectById's null at 0x0065A212).
#[test]
fn get_health_of_no_object_is_minus_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(OBJECT_INVALID)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c + 1000)]), [I(-1)]);
}

/// GetHealth (0x0065A1E0): a creature's slot +0x120 (0x0065A21E) answers its health's current truncated toward
/// zero; with none stored, the properties' default 1.
#[test]
fn get_health_of_a_creature_is_its_current_truncated() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(1)]);
    w.get_mut(c).unwrap().properties.insert((HEALTH, BASE), 50.0);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 7.9);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(7)]);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.4);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(0)]);
}

/// GetHealth (0x0065A1E0): the slot +0x120 of each other kind: a placeable its health (+0x66C, 0 unset, not its
/// maximum), a waypoint 1, an item or a trigger the plain object's -1.
#[test]
fn get_health_of_other_kinds_is_their_slot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(p), I(70)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(0)]);
    w.get_mut(p).unwrap().state.insert("health", 30);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(p)]), [I(30)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(wp)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(item)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(trigger)]), [I(-1)]);
}

/// Runs `command` over `args` (the first on top) with the ability rows and answers whether the script aborted.
fn aborts(world: &mut World, command: u16, args: &[Value]) -> bool {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(world);
    f.data = Some(&AbilityRows);
    machine.run(&script, &mut f).is_err()
}

/// IsAbilityAvailable (0x0065A690) pops the object (0x0065A6A5), then the ability (0x0065A6CC), and pushes one int: a
/// creature meeting 100's prerequisites, given first, then 100, leaves 1 alone on the stack.
#[test]
fn is_ability_available_pops_the_object_then_the_ability_and_pushes_one_int() {
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 12.0);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(1)]);
}

/// IsAbilityAvailable (0x0065A690): a failed object pop returns -0x27F (0x0065A6AE): the script aborts.
#[test]
fn is_ability_available_with_no_object_to_pop_aborts() {
    let mut w = World::default();
    creature(&mut w);
    assert!(aborts(&mut w, IS_ABILITY_AVAILABLE, &[I(5), I(100)]));
}

/// IsAbilityAvailable (0x0065A690): a failed ability pop returns -0x27F too (0x0065A6D3 to 0x0065A6AE): the script
/// aborts.
#[test]
fn is_ability_available_with_no_ability_to_pop_aborts() {
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 12.0);
    assert!(aborts(&mut w, IS_ABILITY_AVAILABLE, &[O(c), F(100.0)]));
}

/// IsAbilityAvailable (0x0065A690): anything GetCreatureById (0x005D58C0) finds no creature for answers 0 (0x0065A716):
/// no object, an unused id, a placeable.
#[test]
fn is_ability_available_of_no_creature_is_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [OBJECT_INVALID, c + 1000, p] {
        assert_eq!(
            call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(o), I(100)]),
            [I(0)],
            "object {o}"
        );
    }
}

/// IsAbilityAvailable (0x0065A690): a creature whose GetStats (0x0069FE20) answers none, without the party's
/// per-member data (stats+0x1B4), answers 0 though it meets 100's prerequisites (0x0065A6F1).
#[test]
fn is_ability_available_without_party_data_is_0() {
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 12.0);
    w.interface.quickbars.remove(&c);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(0)]);
}

/// IsAbilityAvailable (0x0065A690): a creature with its stats answers `CCCreatureStats::IsAbilityAvailable` (0x0071BEF0)
/// as 0 or 1 (MOVZX at 0x0065A705): STR 11 short of 100's 12 is 0, STR 12 is 1.
#[test]
fn is_ability_available_answers_the_stats_as_0_or_1() {
    let mut w = World::default();
    let c = attribute_prerequisite_creature(&mut w, 11.0);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(0)]);
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(12.0), I(BASE)]);
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(1)]);
}

/// GetHealth (0x0065A1E0): a failed object pop answers -0x27F (0x0065A1F4) before anything is pushed: the script
/// aborts with an error.
#[test]
fn get_health_with_no_object_to_pop_aborts() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(5)),
        Op::Action {
            command: GET_HEALTH,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
}

/// IsDead 0x0065A3A0 of a creature: its current health truncated to an int at or below 0
/// (0x00695300's SETLE on slot +0x120); 0.4 is dead, a negative health too, 12 is alive.
#[test]
fn is_dead_0x0065a3a0_of_a_creature_is_its_truncated_health_at_or_below_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().properties.insert((HEALTH, BASE), 50.0);
    for (health, dead) in [(0.4, 1), (0.0, 1), (-3.0, 1), (1.0, 0), (12.0, 0)] {
        w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), health);
        assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(dead)], "health {health}");
    }
}

/// IsDead 0x0065A3A0 of a creature nothing has given health: the default, alive.
#[test]
fn is_dead_0x0065a3a0_of_a_creature_with_no_health_set_is_false() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(0)]);
}

/// IsDead 0x0065A3A0 of a placeable: its health at or below 0; with none set it is 0, dead.
#[test]
fn is_dead_0x0065a3a0_of_a_placeable_is_its_health_at_or_below_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(p)]), [I(1)]);
    w.get_mut(p).unwrap().state.insert("health", 30);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(p)]), [I(0)]);
    w.get_mut(p).unwrap().state.insert("health", -2);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(p)]), [I(1)]);
}

/// IsDead 0x0065A3A0 of a waypoint: its slot +0x120 answers 1, never dead.
#[test]
fn is_dead_0x0065a3a0_of_a_waypoint_is_false() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(wp)]), [I(0)]);
}

/// IsDead 0x0065A3A0 of any other kind (an item, a trigger): the slot answers -1, dead.
#[test]
fn is_dead_0x0065a3a0_of_an_item_or_trigger_is_true() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(item)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(trigger)]), [I(1)]);
}

/// IsDead 0x0065A3A0 of an id that is no object: GetObjectById's null (0x0065A3D1) leaves 0.
#[test]
fn is_dead_0x0065a3a0_of_no_object_is_false() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(OBJECT_INVALID)]), [I(0)]);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(0x7FFF_0000)]), [I(0)]);
}

/// IsDead 0x0065A3A0 pops its one object and pushes one int, leaving what was under it.
#[test]
fn is_dead_0x0065a3a0_pops_one_object_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(O(c)),
        Op::Action {
            command: IS_DEAD,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(7), I(0)]);
}

/// SetDead has no handler in the exe: the calling script aborts (-642), as for 649 and 650.
#[test]
fn set_dead_aborts_the_script() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(1)),
        Op::Const(O(c)),
        Op::Action {
            command: SET_DEAD,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let error = Machine::default()
        .run(&script, &mut Functions::new(&mut w))
        .unwrap_err();
    assert!(error.what.contains("-642"), "{error}");
}

/// GetCreatureManaOrStamina (0x0066CC30) answers property 8's current (slot +0x24, 0x0066CCBC), not its total.
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_answers_the_current_not_the_total() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(40)]);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(12)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(12)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(40)]);
}

/// The current is truncated toward zero (`_ftol2_sse` at 0x0066CCCA): 7.9 answers 7.
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_truncates_the_current() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(40)]);
    w.get_mut(c).unwrap().properties.insert((MANA_STAMINA, CURRENT), 7.9);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(7)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(7)]);
}

/// GetCreatureMana and GetCreatureStamina are one handler: both answer property 8, a warrior's and a mage's alike.
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_is_one_property_whatever_the_class() {
    for class in [1.0, 2.0] {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().properties.insert((27, BASE), class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(30)]);
        call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(18)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(18)], "class {class}");
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(18)], "class {class}");
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (EDI's `OR -1` at 0x0066CC5E).
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_answers_minus_1_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(o)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(o)]), [I(-1)]);
    }
}

#[test]
fn stamina_cleared_and_dead() {
    let mut w = World::default();
    let c = creature(&mut w);
    // A maximum of stamina; the current set above it is held to it, and is the mana too.
    call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(40)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]), [I(40)]);
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(55)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(40)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(40)]);
    // A lower maximum of mana takes the current down with it.
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(25)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(25)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(25)]);
    // SetCreatureMaxMana sets the base: the modifier adds to it.
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(5.0), I(crate::world::properties::MODIFIER)],
    );
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(25)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
    // ClearCreatureProperties: health 1, the bases and currents to their defaults, the
    // modifiers kept.
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
    call(&mut w, c, CLEAR_CREATURE_PROPERTIES, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]), [I(5)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(0)]);
    // IsDead is health at or below 0.
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(0)]);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.0);
    assert_eq!(call(&mut w, c, IS_DEAD, &[O(c)]), [I(1)]);
    // No attack under way: the weapons' values are 0.
    assert_eq!(call(&mut w, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(1)]), [F(0.0)]);
    assert_eq!(call(&mut w, c, GET_WEAPON_BASE_DAMAGE, &[O(c), I(1)]), [I(0)]);
    assert_eq!(
        call(&mut w, c, CAN_USE_CONDITIONED_ABILITY, &[O(c), I(10), I(-1)]),
        [I(1)]
    );
}

#[test]
fn threat_table() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(3.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(4.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(2)]);
    // The most hated first.
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(b)]), [F(7.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(5)]), [O(OBJECT_INVALID)]);
    // An index at or past the end, or negative (an unsigned compare), reads the shared default entry 0x00C0CA74, the
    // bytes {0xFFFFFFFF, 0.0, 0.0} (read in the exe's data): no object, a threat of 0.
    for i in [2, 5, -1, i32::MIN] {
        assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(i)]), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(i)]), [F(0.0)]);
    }
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(a)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(0)]);
}

/// `ThreatTable::Resize` (0x00670BA0) to 0, as ClearThreatTable (0x00673030) calls it: no entry is left, so every index,
/// the first too, reads the shared out-of-range entry (0x00C0CA74): no enemy and no threat, by index or by enemy.
#[test]
fn a_threat_table_resized_to_zero_holds_no_entry() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(3.0)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(0)]);
    for i in [0, 1] {
        assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(i)]), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(i)]), [F(0.0)]);
    }
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(0.0)]);
}

/// After the resize to 0 the table starts again: UpdateThreatTable's growth by one (0x00741E5E) makes the next enemy the
/// only entry, holding its change (at least 0), nothing of the enemies cleared.
#[test]
fn a_cleared_threat_table_grows_again_from_empty() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(50.0)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(-2.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(0.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(4.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(4.0)]);
}

/// GetThreatTableSize (0x0066CBA0) counts the table's entries ((end - begin) / 0xC, 0x0066CBEF): one per enemy, a second
/// update of the same enemy adding none.
#[test]
fn get_threat_table_size_0x0066cba0_counts_one_entry_per_enemy() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(1)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(2.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]),
        [I(1)],
        "the same enemy again"
    );
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(1.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(2)]);
}

/// A creature whose table was never filled answers 0 (the null begin at 0x0066CBE9), as one emptied by ClearThreatTable.
#[test]
fn get_threat_table_size_0x0066cba0_answers_0_for_an_empty_table() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(0)]);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(0)]);
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers 0 (the `JZ` at 0x0066CBD9 keeps ESI's 0): a
/// placeable even with entries of its own, no object, an id naming nothing.
#[test]
fn get_threat_table_size_0x0066cba0_answers_0_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().creature.threat.push((c, 5.0, 0.0));
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(p)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(OBJECT_INVALID)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(p + 1000)]), [I(0)]);
}

/// An enemy ClearEnemyThreat erased is no longer counted: the size falls by one.
#[test]
fn get_threat_table_size_0x0066cba0_drops_an_enemy_cleared() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(3.0)]);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(a)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(1)]);
}

/// A cooldown is kept only for an ability the creature has: `CooldownManager::SetCooldown` (0x0071D630) acts on the entry
/// `AddAbility` made (0x0071EAC0) and does nothing without one, so an AI's or a script's SetCooldown for an ability the
/// creature lacks leaves GetRemainingCooldown at 0.
#[test]
fn a_cooldown_is_kept_only_for_an_ability_the_creature_has() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    w.get_mut(c).unwrap().abilities.add_ability(10);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
}

/// `CooldownManager::FindOrCreate` (0x0071D6D0), from AddAbility: an ability with no entry gets a new one
/// (`CooldownEntry` 0x0071A8F0, both timers 0.0), so it has no cooldown left once given.
#[test]
fn find_or_create_gives_a_new_ability_no_cooldown() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
}

/// FindOrCreate puts the entry on the abilities list (push_back 0x0071D784), the entry SetCooldown (0x0071D630) needs:
/// before AddAbility a SetCooldown does nothing, after it the cooldown is kept.
#[test]
fn find_or_create_makes_the_entry_set_cooldown_needs() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
}

/// FindOrCreate reuses the entry `Find` (0x0071C250) finds, the cooling list's too, with its timers as they are: an
/// ability removed (`Remove` 0x0071C7E0 leaves a cooling entry) and given back still cooling keeps what was left.
#[test]
fn find_or_create_keeps_a_cooling_entry_of_an_ability_given_back() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    w.now = 2.0;
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(4.0)]);
    // Given back after it ran out: none left.
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    w.now = 10.0;
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
}

/// An ability given while its entry is already listed is not listed again (`Contains` 0x0071D774): its cooldown is left
/// as it was, not started over.
#[test]
fn find_or_create_leaves_a_listed_entry_as_it_is() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    assert_eq!(call(&mut w, c, HAS_ABILITY, &[O(c), I(10)]), [I(0)]);
}

/// The entry is the ability's exactly and its tag's without case (`Find` 0x0071C288, `EqualsNoCase` 0x0071C292): an item
/// ability's cooldown set under one case of its tag is read under another, and is not the empty tag's or another tag's.
#[test]
fn find_or_create_matches_the_tag_without_case() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    w.party_state.item_abilities.insert(
        c,
        vec![crate::game::party::item_abilities::ItemInstance {
            ability: 10,
            tag: "Ring".into(),
            item: 1,
        }],
    );
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("RING")]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(6.0)]
    );
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("amulet")]),
        [F(0.0)]
    );
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(11), s("ring")]),
        [F(0.0)]
    );
}

/// `CooldownManager::SetCooldown` (0x0071D630) acts only on an entry on the abilities list (`Contains` 0x0071D656): an
/// ability removed while cooling (its entry left on the cooling list alone) takes no new cooldown, its old one runs on.
#[test]
fn set_cooldown_skips_a_removed_ability_still_cooling() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(20.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    w.now = 2.0;
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(4.0)]);
}

/// A duration under 0 is stored as 0 (0x0071D663-0x0071D674): a negative SetCooldown ends a cooldown under way.
#[test]
fn set_cooldown_stores_a_negative_time_as_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(-3.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
}

/// A second SetCooldown replaces the first (the store at 0x0071D67F), from now, shorter or longer.
#[test]
fn set_cooldown_replaces_what_was_left() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(10.0), s("")]);
    w.now = 1.0;
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(3.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(3.0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(8.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(8.0)]);
}

/// `CooldownManager::Find` 0x0071C250 matches the ability exactly (`CMP [ESI], ECX` at 0x0071C288): another ability under
/// the same tag is not the cooling one.
#[test]
fn find_0x0071c250_matches_the_ability_exactly() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(11), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(11), s("")]), [F(0.0)]);
}

/// Find matches the tag without case (`EqualsNoCase` 0x004C0A50 at 0x0071C292): a cooldown set under one case of a tag
/// is read under any other.
#[test]
fn find_0x0071c250_matches_the_tag_without_case() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    w.party_state.item_abilities.insert(
        c,
        vec![crate::game::party::item_abilities::ItemInstance {
            ability: 10,
            tag: "Ring".into(),
            item: 1,
        }],
    );
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("RING")]);
    for tag in ["ring", "Ring", "RING", "rInG"] {
        assert_eq!(
            call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s(tag)]),
            [F(6.0)],
            "{tag}"
        );
    }
}

/// Another tag is another entry: the ability's own entry (empty tag) and its item instance's (tag "ring") cool apart.
#[test]
fn find_0x0071c250_another_tag_is_another_entry() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    w.party_state.item_abilities.insert(
        c,
        vec![crate::game::party::item_abilities::ItemInstance {
            ability: 10,
            tag: "ring".into(),
            item: 1,
        }],
    );
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(0.0)]
    );
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(3.0), s("ring")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(3.0)]
    );
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("amulet")]),
        [F(0.0)]
    );
}

/// Find walks the cooling list (+0x10, from 0x0071C2B3) after the abilities' list: an ability taken away while it cools
/// (`Remove` 0x0071C7E0) is still found, its time running on.
#[test]
fn find_0x0071c250_reads_the_cooling_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    assert_eq!(call(&mut w, c, HAS_ABILITY, &[O(c), I(10)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    w.now = 2.0;
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(4.0)]);
}

/// Neither list holding the (ability, tag) gives null (0x0071C2F8): no cooldown, 0 left.
#[test]
fn find_0x0071c250_finds_nothing_without_an_entry() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(0.0)]
    );
    assert!(w.get(c).unwrap().creature.cooldowns.is_empty());
}

/// The cooldown under (ability, tag) of `c`.
fn cooldown(w: &World, c: u32, ability: i32, tag: &str) -> Option<Cooldown> {
    w.get(c)
        .unwrap()
        .creature
        .cooldowns
        .get(&(ability, tag.to_string()))
        .copied()
}

/// `CooldownManager::SetCooldown` 0x0071D630: a creature's own ability it holds, under an empty tag, is set cooling for the
/// time given (+0x24 slot 0x54 at 0x0071D68C), from now.
#[test]
fn set_cooldown_0x0071d630_sets_a_held_ability_cooling() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.add_ability(10);
    w.now = 3.0;
    set_cooldown(&mut w, c, 10, "", 6.0);
    let cd = cooldown(&w, c, 10, "").unwrap();
    assert_eq!(cd.end, 9.0);
    assert_eq!(cd.remaining(w.now), 6.0);
}

/// `CooldownManager::SetCooldown` 0x0071D64D: `Find` (0x0071C250) finding no entry sets nothing: an ability the creature does
/// not have, or an item tag no instance holds.
#[test]
fn set_cooldown_0x0071d630_sets_nothing_without_an_entry() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.party_state.item_abilities.insert(
        c,
        vec![crate::game::party::item_abilities::ItemInstance {
            ability: 20,
            tag: "ring".into(),
            item: 5,
        }],
    );
    set_cooldown(&mut w, c, 11, "", 6.0);
    set_cooldown(&mut w, c, 20, "belt", 6.0);
    set_cooldown(&mut w, c, 20, "", 6.0);
    assert!(w.get(c).unwrap().creature.cooldowns.is_empty());
}

/// `CooldownManager::SetCooldown` 0x0071D656: an ability taken away while it cools keeps its entry on the cooling list but
/// off the abilities' list (`Remove` 0x0071C7E0), so `Find` finds it and `Contains` refuses it: it is not set again and its
/// cooldown runs on as it was.
#[test]
fn set_cooldown_0x0071d630_does_not_set_an_ability_taken_away() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.add_ability(12);
    set_cooldown(&mut w, c, 12, "", 5.0);
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(12)]);
    set_cooldown(&mut w, c, 12, "", 20.0);
    let cd = cooldown(&w, c, 12, "").unwrap();
    assert_eq!((cd.end, cd.duration), (5.0, 5.0));
}

/// `CooldownManager::Remove` 0x0071C7E0: an entry not cooling when its ability is taken away (`Contains` on +0x10 false,
/// 0x0071C816) is destroyed (0x0071C81E, 0x0071C824): the ability given back has nothing left, and is set anew.
#[test]
fn remove_0x0071c7e0_leaves_nothing_of_an_entry_not_cooling() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    // Never cooled.
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    // Ran out before it was taken away.
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(3.0), s("")]);
    w.now = 5.0;
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(10)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(10), I(0)]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(8.0), s("")]);
    let cd = cooldown(&w, c, 10, "").unwrap();
    assert_eq!((cd.end, cd.duration), (13.0, 8.0));
}

/// `CooldownManager::SetCooldown` 0x0071D640: `Find` matches an item ability's instance by its tag without case
/// (`EqualsNoCase`), and the cooldown is kept under that tag.
#[test]
fn set_cooldown_0x0071d630_finds_an_item_instance_by_its_tag_without_case() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.party_state.item_abilities.insert(
        c,
        vec![crate::game::party::item_abilities::ItemInstance {
            ability: 20,
            tag: "ring".into(),
            item: 5,
        }],
    );
    set_cooldown(&mut w, c, 20, "RING", 4.0);
    assert_eq!(cooldown(&w, c, 20, "ring").map(|cd| cd.end), Some(4.0));
}

/// `CooldownManager::SetCooldown` 0x0071D663-0x0071D674: a time under 0 is stored as 0; one of 0 or more is kept, and a NaN
/// too (`TEST AH, 0x5` / `JP` at 0x0071D66E jumps past the zeroing for an unordered compare).
#[test]
fn set_cooldown_0x0071d630_stores_a_time_under_0_as_0_and_keeps_a_nan() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.add_ability(10);
    w.now = 2.0;
    set_cooldown(&mut w, c, 10, "", -3.0);
    let cd = cooldown(&w, c, 10, "").unwrap();
    assert_eq!((cd.end, cd.duration), (2.0, 0.0));
    set_cooldown(&mut w, c, 10, "", 0.0);
    assert_eq!(cooldown(&w, c, 10, "").unwrap().duration, 0.0);
    set_cooldown(&mut w, c, 10, "", f32::NAN);
    assert!(cooldown(&w, c, 10, "").unwrap().duration.is_nan());
}

/// `CooldownManager::SetCooldown` 0x0071D67F, 0x0071D691: the duration is kept (+0x20) and the fraction left (+0x34) starts
/// at 1.0; `CooldownManager::Tick` (0x0071C840) then makes it the remaining time over that duration, 0 for a duration not
/// above 0. The fraction is measured against the time set, whatever the ability's table says.
#[test]
fn set_cooldown_0x0071d630_starts_the_fraction_left_at_1_against_the_time_set() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.add_ability(10);
    set_cooldown(&mut w, c, 10, "", 4.0);
    let cd = cooldown(&w, c, 10, "").unwrap();
    assert_eq!(cd.duration, 4.0);
    assert_eq!(cd.fraction(w.now), 1.0);
    assert_eq!(cd.fraction(w.now + 1.0), 0.75);
    assert_eq!(cd.fraction(w.now + 5.0), 0.0);
    set_cooldown(&mut w, c, 10, "", 0.0);
    assert_eq!(cooldown(&w, c, 10, "").unwrap().fraction(w.now), 0.0);
}

/// `CooldownManager::SetCooldown` 0x0071D6A9-0x0071D6B9: an entry already cooling is set anew, its time and duration
/// replaced, and is not put on the cooling list twice.
#[test]
fn set_cooldown_0x0071d630_sets_a_cooling_entry_anew_once() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.add_ability(10);
    set_cooldown(&mut w, c, 10, "", 10.0);
    w.now = 1.0;
    set_cooldown(&mut w, c, 10, "", 2.0);
    let cd = cooldown(&w, c, 10, "").unwrap();
    assert_eq!((cd.end, cd.duration), (3.0, 2.0));
    assert_eq!(w.get(c).unwrap().creature.cooldowns.len(), 1);
}

#[test]
fn cooldowns_expire() {
    let mut w = World::default();
    let c = creature(&mut w);
    let s = |t: &str| Value::String(Arc::from(t));
    w.get_mut(c).unwrap().abilities.add_ability(10);
    call(&mut w, c, SET_COOLDOWN, &[O(c), I(10), F(6.0), s("")]);
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(6.0)]);
    // Another item's is its own.
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(0.0)]
    );
    w.now = 4.0;
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(2.0)]);
    w.now = 7.0;
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
}

/// IsPerceivingHostiles counts a dead hostile still in the list; IsPartyPerceivingHostiles
/// answers the active party's for any creature, nothing for anything else (get_nearest.md).
#[test]
fn perceiving_hostiles_alone_and_as_a_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(5.0, 0.0, 0.0));
    let thing = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(foe).unwrap().state.insert("group", 1);
    w.set_dead_for_test(foe, true);
    w.get_mut(hero).unwrap().creature.perceived.push(foe);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(thing)]), [I(0)]);
    assert_eq!(
        call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(OBJECT_INVALID)]),
        [I(0)]
    );
}

/// A creature of `group` in `c`'s area, for the party's perception tests.
fn of_group(w: &mut World, c: u32, group: i32, at: f32) -> u32 {
    let area = w.get(c).unwrap().area;
    let o = w.add(ObjectType::Creature, "g", "g", area, Vec3::new(at, 0.0, 0.0));
    w.get_mut(o).unwrap().state.insert("group", group);
    o
}

/// `CCParty::IsPerceivingHostiles` (0x0062F9F0) answers FALSE when no active member's perceived list holds a hostile
/// (0x0062FA60: `MOV AL, BL`, BL 0): an empty list, or one of friends only, counts for nothing.
#[test]
fn the_party_perceives_no_hostile_when_no_member_lists_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    let hero = w.hero();
    let friend = of_group(&mut w, c, 0, 3.0);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    w.get_mut(hero).unwrap().creature.perceived.push(friend);
    w.get_mut(c).unwrap().creature.perceived.push(friend);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
}

/// Every active member is asked in turn (0x0062FA00 to 0x0062FA58), not only the leader nor the creature asking: one
/// member's hostile makes the party's answer TRUE (0x0062FA5C), for whichever creature asks.
#[test]
fn any_active_member_perceiving_a_hostile_holds_the_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    let hero = w.hero();
    let foe = of_group(&mut w, c, 1, 5.0);
    w.get_mut(c).unwrap().creature.perceived.push(foe);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PARTY_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    let stranger = of_group(&mut w, c, 0, 8.0);
    assert_eq!(
        call(&mut w, stranger, IS_PARTY_PERCEIVING_HOSTILES, &[O(stranger)]),
        [I(1)]
    );
}

/// Only the active list (+0x238) is walked: a follower waiting in the pool, or a creature outside the party, perceiving
/// a hostile does not make the party's answer TRUE; the same follower made active does.
#[test]
fn only_the_active_party_s_perception_counts() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::AVAILABLE);
    let hero = w.hero();
    let foe = of_group(&mut w, c, 1, 5.0);
    let outsider = of_group(&mut w, c, 0, 2.0);
    w.get_mut(c).unwrap().creature.perceived.push(foe);
    w.get_mut(outsider).unwrap().creature.perceived.push(foe);
    assert_eq!(call(&mut w, hero, IS_PERCEIVING_HOSTILES, &[O(outsider)]), [I(1)]);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
}

/// A member counts by its perceived list (+0xC18, `CCCreature::IsPerceivingHostiles` 0x006AC230), not by who stands
/// near: a hostile beside the hero but not in its list leaves the party's answer FALSE until it is perceived.
#[test]
fn a_hostile_near_but_unperceived_does_not_hold_the_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    let hero = w.hero();
    let friend = of_group(&mut w, c, 0, 3.0);
    let foe = of_group(&mut w, c, 1, 1.0);
    w.get_mut(hero).unwrap().creature.perceived.push(friend);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(0)]);
    w.get_mut(hero).unwrap().creature.perceived.push(foe);
    assert_eq!(call(&mut w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]), [I(1)]);
}

#[test]
fn perception_tactics_and_appearance() {
    let mut w = World::default();
    let c = creature(&mut w);
    // #34: tactics are a follower's: in the pool, no rows yet.
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let area = w.get(c).unwrap().area;
    let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(10.0, 0.0, 0.0));
    let far = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(100.0, 0.0, 0.0));
    w.get_mut(near).unwrap().state.insert("group", 1);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(far)]), [I(0)]);
    // Flat distance: 59 m away and 100 m up is still seen; 61 m is not; one inactive is not.
    let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(59.0, 0.0, 100.0));
    let edge = w.add(ObjectType::Creature, "e", "e", area, Vec3::new(61.0, 0.0, 0.0));
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(edge)]), [I(0)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(high)]), [I(1)]);
    w.get_mut(high).unwrap().active = false;
    call(&mut w, c, CLEAR_PERCEPTION_LIST, &[O(c)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(high)]), [I(0)]);
    assert_eq!(call(&mut w, c, TRIGGER_PERCEPTION, &[O(c), O(near)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING, &[O(c), O(near)]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING_HOSTILES, &[O(c)]), [I(1)]);
    // Not hostile once overridden.
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(near), I(0)]);
    assert_eq!(
        call(&mut w, c, GET_PERCEIVED_CREATURE_LIST, &[O(c), I(1)]),
        [Value::array(OBJECTS, vec![])]
    );
    call(&mut w, c, CLEAR_PERCEPTION_LIST, &[O(c)]);
    assert_eq!(call(&mut w, c, IS_PERCEIVING, &[O(c), O(near)]), [I(0)]);
    // Tactics.
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(6), I(0)]);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(1), I(1), I(2), I(3), I(4), I(5)]);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(6)]);
    assert_eq!(call(&mut w, c, IS_TACTIC_ENABLED, &[O(c), I(1)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(1)]), [I(5)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(2)]), [I(0)]);
    // The weapon set flips; the appearance goes back to the original.
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
    assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(42), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(42)]);
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(-1), I(0)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(c)]), [I(0)]);
    call(&mut w, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(c)]), [I(2)]);
}

#[test]
fn print_integer_is_not_a_state() {
    // STATES' 0 ("no getter") once took PrintInteger (0) for a setter.
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, PRINT_INTEGER, &[I(7), I(0)]);
}

#[test]
fn each_number_answered_once() {
    let modules: [fn(u16) -> Option<u8>; 4] = [
        crate::world::game::arity,
        crate::world::creature::arity,
        crate::game::combat::script_commands::arity,
        crate::game::party::script_commands::arity,
    ];
    for command in 0..=1000u16 {
        let n = modules.iter().filter(|a| a(command).is_some()).count();
        assert!(n <= 1, "{command} answered {n} times");
    }
}

/// abi_base's AbilityType alone: abilities 10 to 12 talents (1), 20 and 21 spells (2), 30 an item's (4).
struct Abilities;

impl crate::world::game::Data for Abilities {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        let kind = match row {
            10..=12 => 1,
            20 | 21 => 2,
            30 => 4,
            _ => return None,
        };
        (table == 1 && column == "AbilityType").then_some(kind)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn ability_lists_by_type_and_cooldown() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.extend([10, 20, 30]);
    w.interface.quickbars.insert(c, Default::default()); // party data, or GetStats is 0 (0x00673144)
    let list = |w: &mut World, kind: i32, cooling: i32| {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(I(cooling)),
                Op::Const(I(kind)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_ABILITY_LIST,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Abilities);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    };
    assert_eq!(list(&mut w, 0, 0), [Value::array(INTS, vec![I(10), I(20)])]);
    assert_eq!(list(&mut w, 2, 0), [Value::array(INTS, vec![I(20)])]);
    assert_eq!(list(&mut w, 4, 0), [Value::array(INTS, vec![])]);
    // SetCooldown on the talent for 5 s: it alone is cooling down, until the 5 s are up.
    call(
        &mut w,
        c,
        SET_COOLDOWN,
        &[O(c), I(10), F(5.0), Value::String("".into())],
    );
    assert_eq!(list(&mut w, 0, 1), [Value::array(INTS, vec![I(10)])]);
    w.now = 5.0;
    assert_eq!(list(&mut w, 0, 1), [Value::array(INTS, vec![])]);
}

/// abi_base's AbilityType for `GetAbilityList`'s tests: 10 to 12 talents (1), 20 and 21 spells (2), 50 a skill (3), 30
/// an item's (4), 40 a type 9; any other no row.
struct AbilityTypes;

impl crate::world::game::Data for AbilityTypes {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        let kind = match row {
            10..=12 => 1,
            20 | 21 => 2,
            50 => 3,
            30 => 4,
            40 => 9,
            _ => return None,
        };
        (table == 1 && column == "AbilityType").then_some(kind)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A creature with the party's data (GetStats is 0 without it, 0x00673144) holding `held`, in that order.
fn ability_holder(w: &mut World, held: &[i32]) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().abilities.extend(held.iter().copied());
    w.interface.quickbars.insert(c, Default::default());
    c
}

/// GetAbilityList(c, kind, cooling) through the script command (0x00673080 over 0x0071D920): the ints answered.
fn ability_list(w: &mut World, c: u32, kind: i32, cooling: i32) -> Vec<i32> {
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(cooling)),
            Op::Const(I(kind)),
            Op::Const(O(c)),
            Op::Action {
                command: GET_ABILITY_LIST,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&AbilityTypes);
    machine.run(&script, &mut f).unwrap();
    match machine.stack() {
        [Value::Array(INTS, v)] => v
            .to_vec()
            .iter()
            .map(|x| match x {
                Value::Int(i) => *i,
                other => panic!("not an int: {other:?}"),
            })
            .collect(),
        other => panic!("not an int array: {other:?}"),
    }
}

fn cool(w: &mut World, c: u32, ability: i32, seconds: f32, tag: &str) {
    call(
        w,
        c,
        SET_COOLDOWN,
        &[O(c), I(ability), F(seconds), Value::String(tag.into())],
    );
}

/// `GetAbilityList` (0x0071D920) type 0: the vectors of types 1, 2 and 3 appended in turn (0x0071D985 to 0x0071D9A6),
/// each in the order given; the item's ability (type 4) is not among them.
#[test]
fn get_ability_list_0x0071d920_type_0_is_talents_then_spells_then_skills() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[21, 50, 12, 30, 20, 10]);
    assert_eq!(ability_list(&mut w, c, 0, 0), [12, 10, 21, 20, 50]);
}

/// `GetAbilityList` (0x0071D920) type 1, 2 or 3: that type's vector alone, in its order (0x0071D973 to 0x0071D97E).
#[test]
fn get_ability_list_0x0071d920_types_1_to_3_are_their_own_vector() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[21, 50, 12, 30, 20, 10]);
    assert_eq!(ability_list(&mut w, c, 1, 0), [12, 10]);
    assert_eq!(ability_list(&mut w, c, 2, 0), [21, 20]);
    assert_eq!(ability_list(&mut w, c, 3, 0), [50]);
}

/// `GetAbilityList` (0x0071D920): type 4 (0x0071D95E), a negative type or one above 4 (0x0071D96E) lists nothing, the
/// cooldown filter or not, even where the creature holds an item ability cooling down.
#[test]
fn get_ability_list_0x0071d920_type_4_or_out_of_range_lists_nothing() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 20, 30, 50]);
    cool(&mut w, c, 30, 5.0, "");
    cool(&mut w, c, 10, 5.0, "");
    for kind in [4, -1, 5, 9] {
        for cooling in [0, 1] {
            assert!(
                ability_list(&mut w, c, kind, cooling).is_empty(),
                "type {kind}, filter {cooling}"
            );
        }
    }
}

/// `GetAbilityVector` (0x007199D0) gives a type outside 1 to 4 the talents' vector, which `AddAbility` filed it in: an
/// ability of abi_base type 9 is listed with the talents, by type 0 and by type 1. One with no row is in no vector.
#[test]
fn get_ability_list_0x0071d920_an_odd_type_is_listed_with_the_talents() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 40, 99, 20]);
    assert_eq!(ability_list(&mut w, c, 1, 0), [10, 40]);
    assert_eq!(ability_list(&mut w, c, 0, 0), [10, 40, 20]);
}

/// The cooldown filter (`ForScript_GetRemainingCooldown(ability, "")` 0x0071DA35, kept where above 0, 0x0071DA46): an
/// ability with no entry, one whose time is up, and one cooling only under another tag are taken out; one cooling under
/// the empty tag stays.
#[test]
fn get_ability_list_0x0071d920_filter_keeps_only_those_cooling_under_the_empty_tag() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 11, 12, 20, 21]);
    cool(&mut w, c, 10, 10.0, "");
    cool(&mut w, c, 12, 10.0, "potion");
    cool(&mut w, c, 20, 5.0, "");
    cool(&mut w, c, 21, 10.0, "");
    w.now = 5.0;
    assert_eq!(ability_list(&mut w, c, 0, 1), [10, 21]);
    assert_eq!(
        ability_list(&mut w, c, 0, 0),
        [10, 11, 12, 20, 21],
        "without the filter, all"
    );
}

/// The filter walks from the end and takes an ability out by moving the last into its place (`SwapRemoveAt`
/// 0x0071D580): from [10, 11, 12] with 11 and 12 cooling, 12 and 11 are kept, then 10 goes and 12 takes its place.
#[test]
fn get_ability_list_0x0071d920_filter_leaves_the_swap_removals_order() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 11, 12]);
    cool(&mut w, c, 11, 5.0, "");
    cool(&mut w, c, 12, 5.0, "");
    assert_eq!(ability_list(&mut w, c, 1, 1), [12, 11]);
}

/// `SwapRemoveAt` (0x0071D580) of the last index copies the last onto itself and shrinks the list by one
/// (0x0071D5FF-0x0071D61F): GetAbilityList's cooldown walk from the end drops a last that is not cooling and leaves the
/// rest in their order.
#[test]
fn ability_list_cooldown_filter_drops_the_last_in_place() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.extend([10, 11, 12]);
    w.interface.quickbars.insert(c, Default::default()); // party data, or GetStats is 0 (0x00673144)
    for a in [10, 11] {
        call(&mut w, c, SET_COOLDOWN, &[O(c), I(a), F(5.0), Value::String("".into())]);
    }
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(1)),
            Op::Const(I(1)),
            Op::Const(O(c)),
            Op::Action {
                command: GET_ABILITY_LIST,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Abilities);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [Value::array(INTS, vec![I(10), I(11)])]);
}

/// #215: GetAbilityList (0x0071D920) gives each type's vector in the order its abilities were given, talents, then
/// spells, then skills; the cooldown filter's swap-removal from the end (0x0071D580) leaves its own order.
#[test]
fn ability_list_keeps_each_types_order() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().abilities.extend([21, 12, 20, 10, 11]);
    w.interface.quickbars.insert(c, Default::default()); // party data, or GetStats is 0 (0x00673144)
    let list = |w: &mut World, kind: i32, cooling: i32| {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(I(cooling)),
                Op::Const(I(kind)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_ABILITY_LIST,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Abilities);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    };
    let ints = |v: &[i32]| [Value::array(INTS, v.iter().copied().map(I).collect())];
    assert_eq!(list(&mut w, 0, 0), ints(&[12, 10, 11, 21, 20]));
    assert_eq!(list(&mut w, 1, 0), ints(&[12, 10, 11]));
    // RemoveAbility keeps the rest in order; given again, it is last.
    call(&mut w, c, REMOVE_ABILITY, &[O(c), I(12)]);
    call(&mut w, c, ADD_ABILITY, &[O(c), I(12), I(0)]);
    assert_eq!(list(&mut w, 1, 0), ints(&[10, 11, 12]));
    // 10 and 21 cooling: from [10, 11, 12, 21, 20] the walk from the end takes 20 off, keeps 21, puts 21 in 12's
    // place, then in 11's, keeps 10.
    for a in [10, 21] {
        call(&mut w, c, SET_COOLDOWN, &[O(c), I(a), F(5.0), Value::String("".into())]);
    }
    assert_eq!(list(&mut w, 0, 1), ints(&[10, 21]));
    // A cooldown under an item's tag is not the empty tag's the exe asks for.
    call(
        &mut w,
        c,
        SET_COOLDOWN,
        &[O(c), I(11), F(5.0), Value::String("potion".into())],
    );
    assert_eq!(list(&mut w, 1, 1), ints(&[10]));
}

/// #215: a tactic's item (`CommandItem`, +0xC8) beside its tag and resref: SetTacticEntry keeps it, the refresh
/// (0x007ACDF0) copies the item's tag, resref and ability, and drops a gone item's id but not its strings; another
/// command clears them; SetTacticPresetID's reset (0x007ABEC0) clears the item and keeps the row's objects.
#[test]
fn a_tactics_item_is_kept_by_id() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(0)]);
    let potion = item(&mut w, c, true);
    {
        let o = w.get_mut(potion).unwrap();
        o.tag = "gen_im_potion_health".into();
        o.resref = "gen_im_hlth_pot".into();
        o.item.as_mut().unwrap().ability = 200_202;
    }
    // A new row: on, no item.
    assert_eq!(tactics_of(&w, c).unwrap().entries[0], Tactic::default());
    assert_eq!(Tactic::default().command_item, OBJECT_INVALID);
    // The screen picks the potion for row 1 (a Use Item row), and a per-follower target.
    call(
        &mut w,
        c,
        SET_TACTIC_ENTRY,
        &[O(c), I(1), I(1), I(1), I(1), I(TACTIC_USE_ITEM), I(-1)],
    );
    {
        let row = w.get_mut(c).unwrap().creature.tactics.get_mut(&1).unwrap();
        row.command_item = potion;
        row.target_object = Some(c);
    }
    assert!(refresh_tactic_items(&mut w, c));
    let row = &tactics_of(&w, c).unwrap().entries[0];
    assert_eq!((row.command_item, row.param), (potion, 200_202));
    assert_eq!(
        (row.item_tag.as_str(), row.item_resref.as_str()),
        ("gen_im_potion_health", "gen_im_hlth_pot")
    );
    assert_eq!(
        call(&mut w, c, GET_TACTIC_COMMAND_ITEM_TAG, &[O(c), I(1)]),
        [Value::String("gen_im_potion_health".into())]
    );
    // SetTacticEntry writes its five alone.
    call(
        &mut w,
        c,
        SET_TACTIC_ENTRY,
        &[O(c), I(1), I(0), I(1), I(1), I(TACTIC_USE_ITEM), I(200_202)],
    );
    let row = &tactics_of(&w, c).unwrap().entries[0];
    assert!(!row.enabled);
    assert_eq!((row.command_item, row.target_object), (potion, Some(c)));
    // The potion gone: no id, the strings kept.
    w.destroy(potion);
    refresh_tactic_items(&mut w, c);
    let row = &tactics_of(&w, c).unwrap().entries[0];
    assert_eq!(
        (row.command_item, row.item_tag.as_str()),
        (OBJECT_INVALID, "gen_im_potion_health")
    );
    // Another command: cleared.
    w.get_mut(c).unwrap().creature.tactics.get_mut(&1).unwrap().command = 4;
    refresh_tactic_items(&mut w, c);
    let row = &tactics_of(&w, c).unwrap().entries[0];
    assert!(row.item_tag.is_empty() && row.item_resref.is_empty());
    // The reset: the item and the strings gone, the objects kept, on.
    let mut t = Tactic {
        enabled: false,
        command: TACTIC_USE_ITEM,
        command_item: 7,
        item_tag: "x".into(),
        target_object: Some(3),
        condition_object: Some(4),
        ..Tactic::default()
    };
    t.reset();
    assert_eq!(
        t,
        Tactic {
            target_object: Some(3),
            condition_object: Some(4),
            ..Tactic::default()
        }
    );
    // Outside the pool: no tactics to refresh.
    let other = creature(&mut w);
    assert!(!refresh_tactic_items(&mut w, other));
}

/// A creature of the party pool with one tactics row (row 1) set to `row`, and an item it holds with tag, resref and
/// ability; for `PartyTacticEntry::RefreshItem` (0x007ACDF0).
fn refresh_item_setup(row: impl FnOnce(u32) -> Tactic) -> (World, u32, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
    let i = item(&mut w, c, true);
    {
        let o = w.get_mut(i).unwrap();
        o.tag = "item_tag".into();
        o.resref = "item_resref".into();
        o.item.as_mut().unwrap().ability = 11;
    }
    let t = row(i);
    w.get_mut(c).unwrap().creature.tactics.insert(1, t);
    (w, c, i)
}

fn refreshed(w: &mut World, c: u32) -> Tactic {
    assert!(refresh_tactic_items(w, c));
    tactics_of(w, c).unwrap().entries[0].clone()
}

/// 0x007ACF81..0x007AD035: Command not 7 empties CommandItem, the tag and the resref; CommandParam stays.
#[test]
fn refresh_item_another_command_clears_the_item() {
    let (mut w, c, _) = refresh_item_setup(|i| Tactic {
        command: 4,
        param: 5,
        command_item: i,
        item_tag: "old_tag".into(),
        item_resref: "old_resref".into(),
        ..Tactic::default()
    });
    let t = refreshed(&mut w, c);
    assert_eq!(t.command_item, OBJECT_INVALID);
    assert!(t.item_tag.is_empty() && t.item_resref.is_empty());
    assert_eq!((t.command, t.param), (4, 5));
}

/// 0x007ACE73..0x007ACEF0: a Use Item row's live item gives its tag, resref and ability; CommandItem stays.
#[test]
fn refresh_item_a_live_item_gives_tag_resref_and_ability() {
    let (mut w, c, i) = refresh_item_setup(|i| Tactic {
        command: TACTIC_USE_ITEM,
        param: 5,
        command_item: i,
        item_tag: "old_tag".into(),
        item_resref: "old_resref".into(),
        ..Tactic::default()
    });
    let t = refreshed(&mut w, c);
    assert_eq!(t.command_item, i);
    assert_eq!(
        (t.item_tag.as_str(), t.item_resref.as_str()),
        ("item_tag", "item_resref")
    );
    assert_eq!(t.param, 11);
}

/// 0x007ACE6D..0x007ACEF7: the item gone, CommandItem becomes -1; tag, resref and CommandParam stay.
#[test]
fn refresh_item_a_gone_item_drops_the_id_and_keeps_the_rest() {
    let (mut w, c, i) = refresh_item_setup(|i| Tactic {
        command: TACTIC_USE_ITEM,
        param: 5,
        command_item: i,
        item_tag: "old_tag".into(),
        item_resref: "old_resref".into(),
        ..Tactic::default()
    });
    w.destroy(i);
    let t = refreshed(&mut w, c);
    assert_eq!(t.command_item, OBJECT_INVALID);
    assert_eq!((t.item_tag.as_str(), t.item_resref.as_str()), ("old_tag", "old_resref"));
    assert_eq!(t.param, 5);
}

/// GetItemById (0x005D5870) finds only an item: an id naming a creature counts as gone.
#[test]
fn refresh_item_an_id_naming_no_item_counts_as_gone() {
    let (mut w, c, _) = refresh_item_setup(|_| Tactic::default());
    let other = creature(&mut w);
    w.get_mut(c).unwrap().creature.tactics.insert(
        1,
        Tactic {
            command: TACTIC_USE_ITEM,
            param: 5,
            command_item: other,
            item_tag: "old_tag".into(),
            item_resref: "old_resref".into(),
            ..Tactic::default()
        },
    );
    let t = refreshed(&mut w, c);
    assert_eq!(t.command_item, OBJECT_INVALID);
    assert_eq!((t.item_tag.as_str(), t.item_resref.as_str()), ("old_tag", "old_resref"));
    assert_eq!(t.param, 5);
}

/// 0x007ACE50 JZ 0x007ACF07: a Use Item row with CommandItem -1 keeps its item, strings and CommandParam.
#[test]
fn refresh_item_a_use_item_row_with_no_item_is_unchanged() {
    let row = Tactic {
        command: TACTIC_USE_ITEM,
        param: 5,
        command_item: OBJECT_INVALID,
        item_tag: "old_tag".into(),
        item_resref: "old_resref".into(),
        ..Tactic::default()
    };
    let kept = row.clone();
    let (mut w, c, _) = refresh_item_setup(move |_| row);
    assert_eq!(refreshed(&mut w, c), kept);
}

/// `PartyTactics::Of` (0x007AD0D0): an id naming no object has no tactics.
#[test]
fn tactics_of_no_object_is_none() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .state
        .insert("follower_state", crate::game::party::membership::AVAILABLE);
    w.destroy(c);
    assert_eq!(tactics_of(&w, c), None);
    assert_eq!(tactics_of(&w, OBJECT_INVALID), None);
}

/// `PartyTactics::Of` (0x007AD0D0) over `GetCreatureById` (0x005D58C0): an object not a creature has none, even with a
/// follower state stored on it.
#[test]
fn tactics_of_a_non_creature_is_none() {
    let mut w = World::default();
    let c = creature(&mut w);
    let i = item(&mut w, c, true);
    w.get_mut(i)
        .unwrap()
        .state
        .insert("follower_state", crate::game::party::membership::AVAILABLE);
    assert!(crate::game::party::membership::in_pool(&w, i));
    assert_eq!(tactics_of(&w, i), None);
}

/// `PartyTactics::Of` (0x007AD0D0): a creature of the pool has its own tactics (+0xC00).
#[test]
fn tactics_of_a_pool_creature_is_its_own() {
    let mut w = World::default();
    let c = creature(&mut w);
    let other = creature(&mut w);
    for o in [c, other] {
        w.get_mut(o)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::AVAILABLE);
    }
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(0)]);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(1), I(3), I(5), I(4), I(6)]);
    call(&mut w, other, SET_NUM_TACTICS, &[O(other), I(1), I(0)]);
    let t = tactics_of(&w, c).unwrap();
    assert_eq!(t.entries.len(), 2);
    let e = &t.entries[1];
    assert_eq!((e.target_type, e.condition, e.command, e.param), (3, 5, 4, 6));
    assert_eq!(tactics_of(&w, other).unwrap().entries.len(), 1);
}

/// `PartyTactics::Of` (0x007AD0D0): a creature outside the pool has no tactics object (+0xC00 null).
#[test]
fn tactics_of_a_creature_outside_the_pool_is_none() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!crate::game::party::membership::in_pool(&w, c));
    assert_eq!(tactics_of(&w, c), None);
}

/// `PartyTactics::RefreshAllItems` (0x007AD070): every row is refreshed by its own rule in one call.
#[test]
fn refresh_all_items_refreshes_every_row() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(0)]);
    let live = item(&mut w, c, true);
    {
        let o = w.get_mut(live).unwrap();
        o.tag = "item_tag".into();
        o.resref = "item_resref".into();
        o.item.as_mut().unwrap().ability = 11;
    }
    let gone = item(&mut w, c, true);
    let old = |command: i32, command_item: u32| Tactic {
        command,
        param: 5,
        command_item,
        item_tag: "old_tag".into(),
        item_resref: "old_resref".into(),
        ..Tactic::default()
    };
    {
        let rows = &mut w.get_mut(c).unwrap().creature.tactics;
        rows.insert(1, old(4, live));
        rows.insert(2, old(TACTIC_USE_ITEM, live));
        rows.insert(3, old(TACTIC_USE_ITEM, gone));
    }
    w.destroy(gone);
    assert!(refresh_tactic_items(&mut w, c));
    let rows = tactics_of(&w, c).unwrap().entries;
    assert_eq!(rows.len(), 3);
    // Another command: cleared.
    assert_eq!(rows[0].command_item, OBJECT_INVALID);
    assert!(rows[0].item_tag.is_empty() && rows[0].item_resref.is_empty());
    // A live item: its tag, resref and ability.
    assert_eq!(rows[1].command_item, live);
    assert_eq!(
        (rows[1].item_tag.as_str(), rows[1].item_resref.as_str(), rows[1].param),
        ("item_tag", "item_resref", 11)
    );
    // A gone item: no id, the rest kept.
    assert_eq!(rows[2].command_item, OBJECT_INVALID);
    assert_eq!(
        (rows[2].item_tag.as_str(), rows[2].item_resref.as_str(), rows[2].param),
        ("old_tag", "old_resref", 5)
    );
}

/// `PartyTactics::RefreshAllItems` (0x007AD070, the JBE at 0x007AD087): a creature with no rows is left as it was.
#[test]
fn refresh_all_items_with_no_rows_does_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    w.get_mut(c).unwrap().creature.tactics.clear();
    let before = tactics_of(&w, c);
    refresh_tactic_items(&mut w, c);
    assert!(w.get(c).unwrap().creature.tactics.is_empty());
    assert_eq!(tactics_of(&w, c), before);
}

/// The tactics tables as the shipped ones have the rows the test uses (137, 139, 140, 141), and abi_base: 50 a
/// talent of UseType 4 shown in tactics with no AOE_Type, 51 a mode (UseType 2) shown, 52 a talent not shown, 60 an
/// item's ability for an enemy (TargetType 4) shown.
struct TacticRows;

impl crate::world::game::Data for TacticRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        let cells: &[(&str, i32)] = match (table, row) {
            // Conditions: 10 under base 1 (AI Status), 20 under base 4 (Clustered, FilterAOE), 30 not for the AI.
            (137, 10) => &[("FollowerAI", 1), ("ConditionBase", 1)],
            (137, 20) => &[("FollowerAI", 1), ("ConditionBase", 4)],
            (137, 30) => &[("FollowerAI", 0), ("ConditionBase", 1)],
            (139, 1) => &[("FollowerAI", 1), ("FilterAOE", 0)],
            (139, 4) => &[("FollowerAI", 1), ("FilterAOE", 1)],
            // Target types: Self 1, Ally 2, Enemy 3.
            (140, 1) => &[("FollowerAI", 1), ("Type", 1)],
            (140, 2) => &[("FollowerAI", 1), ("Type", 2)],
            (140, 3) => &[("FollowerAI", 1), ("Type", 4)],
            // Commands: Attack 2, Use Ability 4, Activate Mode 5, Use Item 7, Use Placeable 8, 19 a UseType 3.
            (141, 2) => &[("FollowerAI", 1), ("ValidForTarget", 68)],
            (141, 4) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 4)],
            (141, 5) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 2)],
            (141, 7) => &[
                ("FollowerAI", 1),
                ("ValidForTarget", 262_143),
                ("UseType", 4),
                ("UseItem", 1),
            ],
            (141, 8) => &[("FollowerAI", 0), ("ValidForTarget", 8)],
            (141, 19) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 3)],
            (1, 50) => &[("AbilityType", 1), ("UseType", 4), ("ShowIntactics", 1)],
            (1, 51) => &[("AbilityType", 1), ("UseType", 2), ("ShowIntactics", 1)],
            (1, 52) => &[("AbilityType", 1), ("UseType", 4)],
            (1, 60) => &[
                ("AbilityType", 4),
                ("UseType", 4),
                ("ShowIntactics", 1),
                ("TargetType", 4),
            ],
            _ => return None,
        };
        Some(cells.iter().find(|c| c.0 == column).map_or(0, |c| c.1))
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// #37: SetTacticEntry's validity test (0x007B0040 through 0x007AFE80, DAOLib dev/script_commands/Party.md, read
/// 2026-10-29): FollowerAI on the four rows, ValidForTarget against the target's Type, the UseType's list; the
/// abilities' AOE filter never on (the base condition's FollowerAI flag passed for its row) and the ability
/// parameter not compared; the item list tests the target type's bit.
#[test]
fn set_tactic_entry_validity() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
    // SetTacticEntry(c, 1, on, target, condition, command, param) with the tables; the row's command after.
    let set = |w: &mut World, target: i32, condition: i32, command: i32, param: i32| {
        w.get_mut(c).unwrap().creature.tactics.remove(&1);
        let args = [O(c), I(1), I(1), I(target), I(condition), I(command), I(param)];
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_TACTIC_ENTRY,
            args: 7,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&TacticRows);
        machine.run(&script, &mut f).unwrap();
        assert!(machine.stack().is_empty(), "SetTacticEntry pushes nothing");
        w.get(c).unwrap().creature.tactics.get(&1).map_or(0, |t| t.command)
    };
    // Attack: an Enemy target only (68 & 4); Self (1) and Ally (2) refused.
    assert_eq!(set(&mut w, 3, 10, 2, 0), 2);
    assert_eq!(set(&mut w, 1, 10, 2, 0), 0);
    assert_eq!(set(&mut w, 2, 10, 2, 0), 0);
    // A condition, a command without FollowerAI, an unknown target type, a UseType 3: refused.
    assert_eq!(set(&mut w, 3, 30, 2, 0), 0);
    assert_eq!(set(&mut w, 4, 10, 8, 0), 0);
    assert_eq!(set(&mut w, 9, 10, 2, 0), 0);
    assert_eq!(set(&mut w, 3, 10, 19, 0), 0);
    // Use Ability with no ability, or only one not shown in tactics: refused.
    assert_eq!(set(&mut w, 1, 10, 4, 50), 0);
    w.get_mut(c).unwrap().abilities.add_ability(52);
    assert_eq!(set(&mut w, 1, 10, 4, 52), 0);
    // One shown: taken, whatever the parameter (not compared) and whatever the base condition's FilterAOE
    // (condition 20's base 4 filters, but the flag 1 is passed: row 1 has no filter).
    w.get_mut(c).unwrap().abilities.add_ability(50);
    assert_eq!(set(&mut w, 1, 10, 4, 999), 4);
    assert_eq!(set(&mut w, 3, 20, 4, 50), 4);
    // A mode: with no mode refused, with one taken.
    assert_eq!(set(&mut w, 1, 10, 5, 0), 0);
    w.get_mut(c).unwrap().abilities.add_ability(51);
    assert_eq!(set(&mut w, 1, 10, 5, 0), 5);
    // Use Item: the party's inventory holds an enemy-target item; taken for Enemy, refused for Self.
    assert_eq!(set(&mut w, 3, 10, 7, -1), 0);
    let party = w.party();
    let i = item(&mut w, c, true);
    w.get_mut(c).unwrap().inventory.retain(|&x| x != i);
    w.get_mut(party).unwrap().inventory.push(i);
    w.get_mut(i).unwrap().item.as_mut().unwrap().ability = 60;
    assert_eq!(set(&mut w, 3, 10, 7, -1), 7);
    assert_eq!(set(&mut w, 1, 10, 7, -1), 0);
}

/// [`TacticRows`] with an abi_base row 0 that fits an enemy target as row 60 does.
struct TacticRowsWithRowZero;

impl crate::world::game::Data for TacticRowsWithRowZero {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        let row = if table == 1 && row == 0 { 60 } else { row };
        crate::world::game::Data::m2da_int(&TacticRows, table, column, row, file)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `PartyTactics::ListItems` (0x007AF6C0) skips an item whose ability is 0 before ABI_base is read (0x007AF790), so
/// the validity test refuses Use Item for it even where a row 0 would fit; ability 60 fits.
#[test]
fn party_tactics_list_items_skips_an_item_with_no_ability_in_the_validity_test() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
    let set = |w: &mut World| {
        w.get_mut(c).unwrap().creature.tactics.remove(&1);
        let args = [O(c), I(1), I(1), I(3), I(10), I(7), I(-1)];
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_TACTIC_ENTRY,
            args: 7,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&TacticRowsWithRowZero);
        machine.run(&script, &mut f).unwrap();
        w.get(c).unwrap().creature.tactics.get(&1).map_or(0, |t| t.command)
    };
    let party = w.party();
    let i = item(&mut w, c, true);
    w.get_mut(c).unwrap().inventory.retain(|&x| x != i);
    w.get_mut(party).unwrap().inventory.push(i);
    w.get_mut(i).unwrap().item.as_mut().unwrap().ability = 0;
    assert_eq!(set(&mut w), 0);
    w.get_mut(i).unwrap().item.as_mut().unwrap().ability = 60;
    assert_eq!(set(&mut w), 7);
}

/// [`TacticRows`] with the Use Ability command type (141 row 4) valid for an Enemy target only (Type 4).
struct TacticRowsUseAbilityOnEnemies;

impl crate::world::game::Data for TacticRowsUseAbilityOnEnemies {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        if (table, column, row) == (141, "ValidForTarget", crate::game::combat::tactics::TACTIC_USE_ABILITY) {
            return Some(4);
        }
        crate::world::game::Data::m2da_int(&TacticRows, table, column, row, file)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `PartyTactics::IsCommandValid` (0x007B0040) from SetTacticEntry: Use Ability not offered for the target type (Self
/// here) is taken when its param is among the creature's listed abilities (0x007B00B0), refused otherwise; offered (Enemy)
/// it is taken whatever the param.
#[test]
fn party_tactics_is_command_valid_takes_a_listed_ability_param_where_use_ability_is_not_offered() {
    let use_ability = crate::game::combat::tactics::TACTIC_USE_ABILITY;
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
    let set = |w: &mut World, target: i32, param: i32| {
        w.get_mut(c).unwrap().creature.tactics.remove(&1);
        let args = [O(c), I(1), I(1), I(target), I(10), I(use_ability), I(param)];
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_TACTIC_ENTRY,
            args: 7,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&TacticRowsUseAbilityOnEnemies);
        machine.run(&script, &mut f).unwrap();
        w.get(c).unwrap().creature.tactics.get(&1).map_or(0, |t| t.command)
    };
    w.get_mut(c).unwrap().abilities.add_ability(50);
    w.get_mut(c).unwrap().abilities.add_ability(52);
    assert_eq!(set(&mut w, 1, 50), use_ability, "a listed ability");
    assert_eq!(set(&mut w, 1, 52), 0, "an ability not shown in tactics");
    assert_eq!(set(&mut w, 1, 999), 0, "not the creature's");
    assert_eq!(set(&mut w, 3, 999), use_ability, "offered: the param is not compared");
}

/// [`TacticRows`] with these cells, (table, row, column, value), put over it.
struct TacticRowsWith(&'static [(i32, i32, &'static str, i32)]);

impl crate::world::game::Data for TacticRowsWith {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        if let Some(c) = self.0.iter().find(|c| (c.0, c.1, c.2) == (table, row, column)) {
            return Some(c.3);
        }
        crate::world::game::Data::m2da_int(&TacticRows, table, column, row, file)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The cells the SetTacticEntry tests add: condition 40 under base 5, whose FollowerAI is 0; condition 41 with a
/// negative base, though 139 has a row -1 with FollowerAI; target type 5 without FollowerAI; command 9 without it.
const SET_ENTRY_CELLS: &[(i32, i32, &str, i32)] = &[
    (137, 40, "FollowerAI", 1),
    (137, 40, "ConditionBase", 5),
    (139, 5, "FollowerAI", 0),
    (137, 41, "FollowerAI", 1),
    (137, 41, "ConditionBase", -1),
    (139, -1, "FollowerAI", 1),
    (140, 5, "FollowerAI", 0),
    (140, 5, "Type", 4),
    (141, 9, "FollowerAI", 0),
    (141, 9, "ValidForTarget", 262_143),
];

/// SetTacticEntry with the tables: what it leaves on the stack.
fn set_tactic_entry(w: &mut World, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: SET_TACTIC_ENTRY,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let data = TacticRowsWith(SET_ENTRY_CELLS);
    let mut f = Functions::new(w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// A pool creature with two fresh tactic rows.
fn entry_rows() -> (World, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(0)]);
    (w, c)
}

/// An Attack (command 2) on an Enemy (target 3) under condition 10: every flag set and valid.
fn attack(o: u32, index: i32, enabled: i32, param: i32) -> [Value; 7] {
    [O(o), I(index), I(enabled), I(3), I(10), I(2), I(param)]
}

fn row(w: &World, c: u32, i: i32) -> Tactic {
    w.get(c).unwrap().creature.tactics.get(&i).cloned().unwrap_or_default()
}

/// SetTacticEntry (0x006615F0) pops the object, the index, then enabled, target type, condition, command and param
/// (0x006615FE-0x00661686), each in its own field, and pushes nothing.
#[test]
fn set_tactic_entry_pops_its_seven_in_order_and_pushes_nothing() {
    let (mut w, c) = entry_rows();
    assert!(set_tactic_entry(&mut w, &attack(c, 1, 0, 7)).is_empty());
    let t = row(&w, c, 1);
    assert_eq!(
        (t.enabled, t.target_type, t.condition, t.command, t.param),
        (false, 3, 10, 2, 7)
    );
}

/// The index counts from 1 (0x0066162C): index 2 writes the second row alone.
#[test]
fn set_tactic_entry_writes_the_one_based_row_alone() {
    let (mut w, c) = entry_rows();
    let first = row(&w, c, 1);
    set_tactic_entry(&mut w, &attack(c, 2, 1, 7));
    assert_eq!((row(&w, c, 2).command, row(&w, c, 2).param), (2, 7));
    assert_eq!(row(&w, c, 1), first);
}

/// Enabled is kept as nonzero (SETNZ at 0x00661802): 5 and -1 are on, 0 off.
#[test]
fn set_tactic_entry_takes_any_nonzero_enabled_as_on() {
    let (mut w, c) = entry_rows();
    for (enabled, on) in [(5, true), (0, false), (-1, true)] {
        set_tactic_entry(&mut w, &attack(c, 1, enabled, 0));
        assert_eq!(row(&w, c, 1).enabled, on, "enabled {enabled}");
    }
}

/// Only +0x58, +0x68, +0x88, +0xA8 and +0xB8 are written: the row's objects, item, tag and resref stay.
#[test]
fn set_tactic_entry_keeps_the_rows_objects_item_and_strings() {
    let (mut w, c) = entry_rows();
    let kept = Tactic {
        target_object: Some(40),
        condition_object: Some(41),
        command_item: 42,
        item_tag: "tag".into(),
        item_resref: "resref".into(),
        ..Tactic::default()
    };
    w.get_mut(c).unwrap().creature.tactics.insert(1, kept.clone());
    set_tactic_entry(&mut w, &attack(c, 1, 1, 7));
    let t = row(&w, c, 1);
    assert_eq!(
        (
            t.target_object,
            t.condition_object,
            t.command_item,
            t.item_tag.as_str(),
            t.item_resref.as_str()
        ),
        (Some(40), Some(41), 42, "tag", "resref")
    );
    assert_eq!(
        (t.enabled, t.target_type, t.condition, t.command, t.param),
        (true, 3, 10, 2, 7)
    );
}

/// EntryOf (0x007ADCF0) finds no row at 0, below it or past the count: nothing written (0x006617F6).
#[test]
fn set_tactic_entry_out_of_range_writes_nothing() {
    let (mut w, c) = entry_rows();
    let before = tactics_of(&w, c);
    for i in [0, -1, i32::MIN, 3, i32::MAX] {
        assert!(set_tactic_entry(&mut w, &attack(c, i, 1, 7)).is_empty(), "index {i}");
        assert_eq!(tactics_of(&w, c), before, "index {i}");
    }
}

/// No tactics object (out of the pool), a placeable, or no object: EntryOf null, nothing written.
#[test]
fn set_tactic_entry_without_a_tactics_object_writes_nothing() {
    let (mut w, c) = entry_rows();
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("follower_state", 2);
    for o in [p, 9999, OBJECT_INVALID] {
        assert!(set_tactic_entry(&mut w, &attack(o, 1, 1, 7)).is_empty(), "object {o}");
    }
    assert_eq!(row(&w, c, 1).command, 0);
    w.get_mut(c).unwrap().state.insert("follower_state", 0);
    set_tactic_entry(&mut w, &attack(c, 1, 1, 7));
    assert_eq!(row(&w, c, 1).command, 0);
}

/// A condition whose 137 FollowerAI is 0 (row 30) is refused (0x006617B4).
#[test]
fn set_tactic_entry_refuses_a_condition_without_follower_ai() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(3), I(30), I(2), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
}

/// The base condition's 139 FollowerAI must be set (0x006617D2): condition 40's base 5 has 0 and is refused;
/// condition 10's base 1 has it and is taken.
#[test]
fn set_tactic_entry_refuses_a_base_condition_without_follower_ai() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(3), I(40), I(2), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
    set_tactic_entry(&mut w, &attack(c, 1, 1, 7));
    assert_eq!(row(&w, c, 1).command, 2);
}

/// A negative base jumps past table 139's lookup (JL at 0x00661740): condition 41's base -1 leaves the flag 0 and is refused,
/// though 139 has a row -1 with FollowerAI.
#[test]
fn set_tactic_entry_refuses_a_negative_base_condition_unread() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(3), I(41), I(2), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
}

/// A target type whose 140 FollowerAI is 0 (row 5, Type 4 as Enemy's) is refused (0x006617BE).
#[test]
fn set_tactic_entry_refuses_a_target_type_without_follower_ai() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(5), I(10), I(2), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
}

/// A command whose 141 FollowerAI is 0 (row 9) is refused (0x006617C8).
#[test]
fn set_tactic_entry_refuses_a_command_without_follower_ai() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(3), I(10), I(9), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
}

/// All four flags set, IsCommandValid (0x007B0040) still decides (0x006617DC): Attack's ValidForTarget 68 has no bit
/// for Self (Type 1), so Attack on Self is refused; on an Enemy (Type 4) taken.
#[test]
fn set_tactic_entry_refuses_what_is_command_valid_refuses() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &[O(c), I(1), I(1), I(1), I(10), I(2), I(7)]);
    assert_eq!(row(&w, c, 1).command, 0);
    set_tactic_entry(&mut w, &attack(c, 1, 1, 7));
    assert_eq!(row(&w, c, 1).command, 2);
}

/// A refused write leaves every row as it was, and the count: a row already set keeps its five.
#[test]
fn set_tactic_entry_refused_leaves_the_rows_as_they_were() {
    let (mut w, c) = entry_rows();
    set_tactic_entry(&mut w, &attack(c, 1, 1, 7));
    let before = tactics_of(&w, c);
    for args in [
        [O(c), I(1), I(0), I(3), I(30), I(2), I(8)],
        [O(c), I(1), I(0), I(1), I(10), I(2), I(8)],
        [O(c), I(1), I(0), I(3), I(10), I(9), I(8)],
    ] {
        set_tactic_entry(&mut w, &args);
        assert_eq!(tactics_of(&w, c), before);
    }
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
}

fn item(world: &mut World, holder: u32, droppable: bool) -> u32 {
    let area = world.get(holder).unwrap().area;
    let id = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.get_mut(id).unwrap().item = Some(crate::game::items::ItemData {
        base_item: 1,
        variation: 0,
        material: 0,
        material_progress: 0,
        stack: 1,
        owner: holder,
        droppable,
        stealable: false,
        indestructible: false,
        irremovable: false,
        plot: false,
        unique: false,
        damaged: false,
        made: false,
        no_template: false,
        heraldry: 0,
        newly_acquired: false,
        value: 0,
        base_cost: 0,
        sub_group: 0,
        trade: 0,
        ability: 0,
        applied: Vec::new(),
        props: Default::default(),
        runes: Vec::new(),
        reservations: Vec::new(),
        property_vfx: Default::default(),
    });
    world.get_mut(holder).unwrap().inventory.push(id);
    id
}

#[test]
fn body_bag_spawned_for_the_dead_with_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().position = Vec3::new(3.0, 4.0, 5.0);
    // Alive, or dead with nothing to loot: no bag (unless forced).
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    w.set_dead_for_test(c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(OBJECT_INVALID)]);
    // Dead with a droppable item: a bag at its place, empty: its items stay on the creature
    // until the bag is opened or the corpse decays.
    let kept = item(&mut w, c, false);
    let loot = item(&mut w, c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    let b = w.get(bag).unwrap();
    assert_eq!(
        (b.kind, b.resref.as_str(), b.position),
        (ObjectType::Placeable, BODY_BAG, Vec3::new(3.0, 4.0, 5.0))
    );
    assert!(b.inventory.is_empty());
    // The bag is plot (its slot 0x164, `ForScript_SetPlot` 0x00699FD0, at 0x006A9343): IsPlot answers TRUE.
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(bag)]), [I(1)]);
    assert_eq!(w.get(loot).unwrap().item.as_ref().unwrap().owner, c);
    assert_eq!(w.get(c).unwrap().inventory, [kept, loot]);
    // Spawned again, the same bag; forced, a living creature gets one too.
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
    let living = creature(&mut w);
    call(&mut w, living, SPAWN_BODY_BAG, &[O(living), I(1)]);
    assert_ne!(
        call(&mut w, living, GET_CREATURE_BODY_BAG, &[O(living)]),
        [O(OBJECT_INVALID)]
    );
    // A bag destroyed is still recorded (+0x790), and GetCreatureBodyBag (0x0065F3D0) answers its id.
    w.destroy(bag);
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
}

/// `ScriptCommand::GETCREATUREBODYBAG` (0x0065F3D0): a creature's recorded bag (+0x790, read at 0x0065F407), one object pushed.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_the_recorded_bag() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = spawn(&mut w, c, 1).unwrap();
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
}

/// No lookup of the bag between the read (0x0065F407) and the push (0x0065F414): a destroyed bag's id is answered still.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_a_destroyed_bags_id() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = spawn(&mut w, c, 1).unwrap();
    w.destroy(bag);
    assert!(w.get(bag).is_none());
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
}

/// A creature with no bag recorded answers OBJECT_INVALID (+0x790's -1).
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_none_with_no_bag_recorded() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(OBJECT_INVALID)]);
}

/// `GetCreatureById` (0x005D58C0) finds no creature (`JZ` at 0x0065F405): OBJECT_INVALID (`OR ESI,-1` at 0x0065F3DD), for a
/// placeable, the bag itself included, even one given a "body_bag" of its own.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_none_for_an_object_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = spawn(&mut w, c, 1).unwrap();
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(bag)]), [O(OBJECT_INVALID)]);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("body_bag", bag as i32);
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(p)]), [O(OBJECT_INVALID)]);
}

/// An id that is no object answers OBJECT_INVALID.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_none_for_no_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(OBJECT_INVALID)]),
        [O(OBJECT_INVALID)]
    );
    assert_eq!(
        call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(0x12345)]),
        [O(OBJECT_INVALID)]
    );
}

/// Exactly one object pushed (StackPushObject at 0x0065F414), over what the stack held: the cell under the argument stays.
#[test]
fn get_creature_body_bag_0x0065f3d0_pushes_one_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(9)),
        Op::Const(O(c)),
        Op::Action {
            command: GET_CREATURE_BODY_BAG,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(9), O(OBJECT_INVALID)]);
}

/// SpawnBodyBag (0x006A91E0) with `force` (0 or 1) on `c`, then the bag the creature records (+0x790), stored or not.
fn spawn(w: &mut World, c: u32, force: i32) -> Option<u32> {
    call(w, c, SPAWN_BODY_BAG, &[O(c), I(force)]);
    w.get(c).unwrap().state.get("body_bag").map(|&b| b as u32)
}

/// The body bags in the world.
fn bags(w: &World) -> usize {
    w.ids()
        .into_iter()
        .filter(|&i| w.get(i).is_some_and(|o| o.resref == BODY_BAG))
        .count()
}

#[test]
fn unforced_a_living_creature_gets_no_bag() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    assert_eq!(spawn(&mut w, c, 0), None);
    assert_eq!(bags(&w), 0);
}

#[test]
fn unforced_a_dead_creature_with_no_loot_and_no_bag_gets_none() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, false);
    w.set_dead_for_test(c, true);
    assert_eq!(spawn(&mut w, c, 0), None);
    assert_eq!(bags(&w), 0);
    // Money is loot (HasLootableItems 0x006A90D0 asks it first).
    w.set_money(c, 5);
    assert!(spawn(&mut w, c, 0).is_some());
}

#[test]
fn unforced_a_dead_pooled_creature_gets_no_bag() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    w.get_mut(c).unwrap().creature.pool = Some(crate::world::pool::PoolRef {
        name: "pool".into(),
        available: false,
    });
    assert_eq!(spawn(&mut w, c, 0), None);
    assert_eq!(bags(&w), 0);
}

/// `ScriptCommand::SPAWNBODYBAG` (0x0065E3A0): the object popped first, then bForce; a dead creature with loot gets its bag
/// (`ForScript_SpawnBodyBag` called at 0x0065E40A), and the handler pushes nothing.
#[test]
fn spawn_body_bag_0x0065e3a0_pops_the_object_then_bforce() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    assert!(call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]).is_empty());
    assert_ne!(body_bag_of(&w, c), None);
    assert_eq!(bags(&w), 1);
}

/// Runs SpawnBodyBag with the object alone as its one argument, over `under` already on the stack; the stack it leaves.
fn spawn_one_argument(w: &mut World, c: u32, under: Value) -> Vec<Value> {
    let ops = vec![
        Op::Const(under),
        Op::Const(O(c)),
        Op::Action {
            command: SPAWN_BODY_BAG,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(w)).unwrap();
    machine.stack().to_vec()
}

fn body_bag_of(w: &World, c: u32) -> Option<u32> {
    w.get(c).unwrap().state.get("body_bag").map(|&b| b as u32)
}

/// 0x0065E3D1 `CMP argc,1 / JLE`: with one argument bForce is not popped and stays 0 (0x0065E3B5). The cell under the object
/// stays on the stack and bForce is the 0 stored at 0x0065E3B5: a living creature gets no bag, a dead one with loot still
/// gets one.
#[test]
fn spawn_body_bag_0x0065e3a0_with_one_argument_is_unforced() {
    let mut w = World::default();
    let living = creature(&mut w);
    item(&mut w, living, true);
    assert_eq!(spawn_one_argument(&mut w, living, I(1)), [I(1)]);
    assert_eq!(body_bag_of(&w, living), None);
    assert_eq!(bags(&w), 0);
    let dead = creature(&mut w);
    item(&mut w, dead, true);
    w.set_dead_for_test(dead, true);
    assert_eq!(spawn_one_argument(&mut w, dead, I(0)), [I(0)]);
    assert_ne!(body_bag_of(&w, dead), None);
}

/// `SETNZ` at 0x0065E404: any nonzero bForce forces the bag, 2 and -1 as well as 1.
#[test]
fn spawn_body_bag_0x0065e3a0_takes_any_nonzero_bforce_as_forced() {
    let mut w = World::default();
    let a = creature(&mut w);
    assert_ne!(spawn(&mut w, a, 2), None);
    let b = creature(&mut w);
    assert_ne!(spawn(&mut w, b, -1), None);
    assert_eq!(bags(&w), 2);
}

/// `GetCreatureById` (0x005D58C0) answers null for anything not a creature (`JZ` at 0x0065E3FD): forced or not, a placeable
/// gets no bag and is left as it was.
#[test]
fn spawn_body_bag_0x0065e3a0_ignores_an_object_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let before = w.get(p).unwrap().state.clone();
    assert!(call(&mut w, c, SPAWN_BODY_BAG, &[O(p), I(1)]).is_empty());
    assert_eq!(w.get(p).unwrap().state, before);
    assert_eq!(bags(&w), 0);
}

/// No object: nothing is done, nothing pushed, and the script runs on (0 at 0x0065E40F, not the -639 of a failed pop).
#[test]
fn spawn_body_bag_0x0065e3a0_does_nothing_for_no_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(call(&mut w, c, SPAWN_BODY_BAG, &[O(OBJECT_INVALID), I(1)]).is_empty());
    assert_eq!(bags(&w), 0);
}

/// The handler pushes nothing whatever happens (0x0065E40F-0x0065E414): forced on a living creature, a bag and an empty stack.
#[test]
fn spawn_body_bag_0x0065e3a0_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(1)]).is_empty());
    assert_ne!(body_bag_of(&w, c), None);
    assert!(call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]).is_empty());
}

/// The new bag: a placeable `gen_ip_bodybag` in the creature's area at its place, its orientation vector copied as it is
/// (`SetOrientation` 0x00694CE0), plot, interactive, a body bag, named as the creature; each linked to the other.
#[test]
fn a_dead_creature_with_loot_gets_a_new_bag_linked_both_ways() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    let o = w.get_mut(c).unwrap();
    o.position = Vec3::new(1.0, 2.0, 3.0);
    o.orientation = Vec3::new(0.0, 2.0, 0.0);
    o.strings.insert("name", "Genlock".into());
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let area = w.get(c).unwrap().area;
    let b = w.get(bag).unwrap();
    assert_eq!(
        (b.kind, b.resref.as_str(), b.area, b.position, b.orientation),
        (
            ObjectType::Placeable,
            BODY_BAG,
            area,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 2.0, 0.0)
        )
    );
    assert_eq!(b.state.get("plot"), Some(&1));
    assert_eq!(b.state.get("interactive"), Some(&1));
    assert_eq!(b.state.get(crate::world::objects::placeables::IS_BODY_BAG), Some(&1));
    assert_eq!(b.state.get("body_bag_of"), Some(&(c as i32)));
    assert_eq!(b.strings.get("name").map(String::as_str), Some("Genlock"));
}

/// A bag recorded is taken again (`GetPlaceableById` 0x005D5B40), none made, whatever the loot: moved to the creature and made
/// interactive again.
#[test]
fn a_recorded_bag_is_used_again_and_moved_to_the_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let i = item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    // No loot left: the recorded bag still passes the test (0x006A9255).
    w.get_mut(i).unwrap().item.as_mut().unwrap().droppable = false;
    let o = w.get_mut(c).unwrap();
    o.position = Vec3::new(7.0, 8.0, 9.0);
    o.orientation = Vec3::new(1.0, 0.0, 0.0);
    w.get_mut(bag).unwrap().state.insert("interactive", 0);
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    assert_eq!(bags(&w), 1);
    let b = w.get(bag).unwrap();
    assert_eq!(
        (b.position, b.orientation),
        (Vec3::new(7.0, 8.0, 9.0), Vec3::new(1.0, 0.0, 0.0))
    );
    assert_eq!(b.state.get("interactive"), Some(&1));
}

/// +0x790 is read as it stands: a recorded bag since destroyed still passes the test, `GetPlaceableById` answers null and
/// nothing is made (0x006A92EA).
#[test]
fn a_recorded_bag_that_is_gone_makes_no_new_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    w.destroy(bag);
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    assert_eq!(bags(&w), 0);
    // Forced, the same.
    assert_eq!(spawn(&mut w, c, 1), Some(bag));
    assert_eq!(bags(&w), 0);
}

#[test]
fn forced_a_living_creature_without_loot_gets_a_bag() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = spawn(&mut w, c, 1).unwrap();
    assert_eq!(w.get(bag).unwrap().kind, ObjectType::Placeable);
    assert_eq!(bags(&w), 1);
}

/// `GetArea` (slot 0xA0) answering null ends it (0x006A927E), forced or not.
#[test]
fn a_creature_in_no_area_gets_no_bag_even_forced() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    w.get_mut(c).unwrap().area = OBJECT_INVALID;
    assert_eq!(spawn(&mut w, c, 1), None);
    assert_eq!(spawn(&mut w, c, 0), None);
    assert_eq!(bags(&w), 0);
}

/// A reused bag is only placed (`SetPosition` 0x00695540 and the rest): its area and its activity stay as they are.
#[test]
fn a_reused_bag_keeps_its_area_and_activity() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let b = w.get_mut(bag).unwrap();
    b.area = elsewhere;
    b.active = false;
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    let b = w.get(bag).unwrap();
    assert_eq!((b.area, b.active), (elsewhere, false));
}

/// `CCItem::IsDroppableByte` (0x006A4440) answers the item's byte +0x4B0: a creature with no money whose one item has it
/// set, in its backpack or worn (`HasLootableItems` 0x006A90D0 asks it of both), has loot.
#[test]
fn an_item_with_its_droppable_byte_set_is_loot_in_the_backpack_or_worn() {
    let mut w = World::default();
    let c = creature(&mut w);
    let i = item(&mut w, c, true);
    assert!(super::body_bag::has_loot(&w, w.get(c).unwrap()));
    // The same item worn, not in the backpack.
    let o = w.get_mut(c).unwrap();
    o.inventory.retain(|&x| x != i);
    o.equipped.insert(0, i);
    assert!(super::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// With the byte clear (MakeAmmunition 0x006A0750 clears it; SetItemDroppable FALSE too), the item is no loot: a creature
/// with no money and only such items, carried and worn, has none, and setting the byte on one makes it loot.
#[test]
fn an_item_with_its_droppable_byte_clear_is_no_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let carried = item(&mut w, c, false);
    let worn = item(&mut w, c, false);
    let o = w.get_mut(c).unwrap();
    o.inventory.retain(|&x| x != worn);
    o.equipped.insert(0, worn);
    assert_eq!(w.money(c), 0);
    assert!(!super::body_bag::has_loot(&w, w.get(c).unwrap()));
    w.get_mut(carried).unwrap().item.as_mut().unwrap().droppable = true;
    assert!(super::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// `HasLootableItems` (0x006A90D0): money above 0 in the purse (+0xBF0 -> +0x28 -> +0x90, the JLE at 0x006A90FA) is loot
/// with no item at all.
#[test]
fn has_lootable_items_0x006a90d0_money_alone_is_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!super::body_bag::has_loot(&w, w.get(c).unwrap()));
    w.set_money(c, 1);
    assert!(super::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// `HasLootableItems` (0x006A90D0): the money test is signed (JLE at 0x006A90FA): a purse below 0 with no droppable item is
/// no loot.
#[test]
fn has_lootable_items_0x006a90d0_money_below_zero_is_no_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, false);
    w.set_money(c, -5);
    assert!(!super::body_bag::has_loot(&w, w.get(c).unwrap()));
    w.set_money(c, 0);
    assert!(!super::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// `HasLootableItems` (0x006A90D0) reads the creature's +0xBF0 inventory, which a pool member shares with the party: the
/// party's money, or a droppable item in the shared backpack, is the member's loot.
#[test]
fn has_lootable_items_0x006a90d0_a_pool_members_purse_and_backpack_are_the_partys() {
    let mut w = World::default();
    let hero = w.hero();
    let party = w.party();
    assert!(crate::game::party::membership::in_pool(&w, hero));
    assert!(w.get(hero).unwrap().inventory.is_empty());
    assert!(!super::body_bag::has_loot(&w, w.get(hero).unwrap()));
    let shared = item(&mut w, party, true);
    assert!(super::body_bag::has_loot(&w, w.get(hero).unwrap()));
    w.get_mut(party).unwrap().inventory.retain(|&x| x != shared);
    assert!(!super::body_bag::has_loot(&w, w.get(hero).unwrap()));
    w.set_money(hero, 3);
    assert_eq!(
        w.get(party)
            .unwrap()
            .state
            .get(crate::game::items::money::MONEY)
            .copied(),
        Some(3)
    );
    assert!(super::body_bag::has_loot(&w, w.get(hero).unwrap()));
}

/// The loot panel of a corpse is titled with the dead creature's name, which the bag holds itself (so it outlives the corpse):
/// SpawnBodyBag's slot 0x130 (0x0074CFC0) copies the creature's name to the bag.
#[test]
fn the_body_bag_carries_the_dead_creatures_name() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().strings.insert("name", "Bandit Leader".into());
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    assert_eq!(
        w.get(bag).unwrap().strings.get("name").map(String::as_str),
        Some("Bandit Leader")
    );
}

/// A creature SetLocName named (a strref, no text): slot 0x130 (0x0074CFC0) gives the bag that strref, the creature's LocString
/// whole, not a name of its own.
#[test]
fn the_body_bag_takes_the_strref_set_loc_name_gave_its_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("name_strref", 1234);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let b = w.get(bag).unwrap();
    assert_eq!((b.state.get("name_strref"), b.strings.get("name")), (Some(&1234), None));
}

/// A creature with both a text (SetName's) and a strref (SetLocName's, which SetName leaves): slot 0x130 (0x0074CFC0) copies
/// the LocString whole, so the bag has both (the dword at +4, 0x0074CFF5, and the wstring at +8, 0x0074CFFC).
#[test]
fn the_body_bag_takes_both_the_text_and_the_strref_of_its_creatures_name() {
    let mut w = World::default();
    let c = creature(&mut w);
    let o = w.get_mut(c).unwrap();
    o.strings.insert("name", "Hurlock".into());
    o.state.insert("name_strref", 55);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let b = w.get(bag).unwrap();
    assert_eq!(
        (b.state.get("name_strref"), b.strings.get("name").map(String::as_str)),
        (Some(&55), Some("Hurlock"))
    );
}

/// A recorded bag taken again is renamed whole by slot 0x130 (0x0074CFC0): the creature's current name, the bag's old text gone.
#[test]
fn a_recorded_bag_takes_the_creatures_current_name() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().strings.insert("name", "Genlock".into());
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let o = w.get_mut(c).unwrap();
    o.strings.remove("name");
    o.state.insert("name_strref", 77);
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    let b = w.get(bag).unwrap();
    assert_eq!((b.state.get("name_strref"), b.strings.get("name")), (Some(&77), None));
}

/// SpawnBodyBag gives the bag its creature's orientation vector as it stands (`SetOrientation` 0x00694CE0 copies the four
/// words at +0x130 whole, no normalising): a tilted vector of length 2 stays tilted and of length 2.
#[test]
fn set_orientation_0x00694ce0_the_body_bag_takes_the_creatures_vector_whole() {
    let mut w = World::default();
    let c = creature(&mut w);
    let facing = Vec3::new(0.0, 1.6, 1.2);
    w.get_mut(c).unwrap().orientation = facing;
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    assert_eq!(w.get(bag).unwrap().orientation, facing);
}

#[test]
fn the_threat_tables_cap_and_floor() {
    // UpdateThreatTable as threatsystem.md reads the exe (0x00741D80).
    let mut t = Vec::new();
    for (enemy, threat) in [(1, 5.0), (2, 4.0), (3, 3.0), (4, 2.0), (5, 1.0)] {
        update_threat(&mut t, enemy, threat);
    }
    // At 5, a newcomer below the fifth is not taken; one at least as much is, to 6.
    update_threat(&mut t, 6, 0.5);
    assert_eq!(t.len(), 5);
    update_threat(&mut t, 6, 1.0);
    assert_eq!(t.len(), 6);
    // At 6 a newcomer goes in and the 6th-ranked out, whoever is lowest.
    update_threat(&mut t, 7, 0.1);
    assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 7]);
    // An update at 6 erases the 6th-ranked: back to 5.
    update_threat(&mut t, 1, -100.0);
    assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 3, 4, 5, 7]);
    // A threat never below 0; a negative change for a newcomer is a 0 entry.
    let mut t = Vec::new();
    update_threat(&mut t, 9, -3.0);
    assert_eq!(t, [(9, 0.0, 0.0)]);
    // At 5 the newcomer is held to the fifth's stored plus proximity (0x00741D80 adds +4 and +8).
    let mut t = vec![
        (1, 90.0, 0.0),
        (2, 80.0, 0.0),
        (3, 70.0, 0.0),
        (4, 60.0, 0.0),
        (5, 1.0, 50.0),
    ];
    update_threat(&mut t, 6, 10.0);
    assert_eq!(t.len(), 5);
    update_threat(&mut t, 6, 51.0);
    assert_eq!(t[4..], [(5, 1.0, 50.0), (6, 51.0, 0.0)]);
    // Ties keep their order, as the exe's insertion sort (0x00741610) keeps them.
    let mut t = Vec::new();
    for enemy in [3, 1, 2] {
        update_threat(&mut t, enemy, 4.0);
    }
    assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [3, 1, 2]);
}

#[test]
fn threat_decays_and_nears_each_frame() {
    let mut w = World::default();
    let c = creature(&mut w);
    let far = w.add(
        ObjectType::Creature,
        "far",
        "far",
        w.module(),
        Vec3::new(90.0, 0.0, 0.0),
    );
    let near = w.add(
        ObjectType::Creature,
        "near",
        "near",
        w.module(),
        Vec3::new(30.0, 0.0, 5.0),
    );
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(far), F(20.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(near), F(10.0)]);
    w.get_mut(c).unwrap().properties.insert((40, BASE), -0.5);
    let run = |w: &mut World, ms: f32| decay_threat(&mut Functions::new(w), ms);
    // Out of combat: nothing.
    run(&mut w, 1000.0);
    assert_eq!(w.get(c).unwrap().creature.threat, [(far, 20.0, 0.0), (near, 10.0, 0.0)]);
    w.get_mut(c).unwrap().state.insert("combat_state", 2);
    run(&mut w, 2000.0);
    // Decayed 1.0; the flat distance 30 gives 50; the near one now leads.
    let t = w.get(c).unwrap().creature.threat.clone();
    assert_eq!(t, [(near, 9.0, 50.0), (far, 19.0, 0.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(near)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(near)]),
        [F(59.0)]
    );
    // A non-combatant is left alone.
    w.get_mut(c).unwrap().state.insert("combatant", 1);
    run(&mut w, 2000.0);
    assert_eq!(w.get(c).unwrap().creature.threat, t);
    w.get_mut(c).unwrap().state.insert("combatant", 0);
    // Never below 0, and an entry at 0 stays.
    run(&mut w, 100000.0);
    let t = &w.get(c).unwrap().creature.threat;
    assert_eq!((t[0].1, t[1].1, t.len()), (0.0, 0.0, 2));
}

#[test]
fn threat_on_a_creature_alone_the_enemy_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(OBJECT_INVALID), F(2.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(1)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(OBJECT_INVALID)]),
        [F(2.0)]
    );
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(c), F(2.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(p)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(-1)]), [F(0.0)]);
}

/// UpdateThreatTable (0x00659EE0) pops the creature (0x00659EF5), then the enemy (0x00659F1C), then the change
/// (0x00659F36), and the creature's table takes the enemy with the change.
#[test]
fn update_threat_table_pops_the_creature_the_enemy_then_the_change() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(a, 5.0, 0.0)]);
    assert!(w.get(a).unwrap().creature.threat.is_empty());
}

/// A failed pop (0x00659EFC, 0x00659F23, 0x00659F3D) answers -639 (0x00659EFE): the script fails and no table changes.
#[test]
fn update_threat_table_with_a_failed_pop_aborts_and_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    for args in [
        vec![O(c), O(a), I(5)],
        vec![O(c), I(1), F(5.0)],
        vec![I(1), O(a), F(5.0)],
    ] {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: UPDATE_THREAT_TABLE,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
        assert!(w.get(c).unwrap().creature.threat.is_empty());
    }
}

/// ForScript_UpdateThreatTable (0x00741D80, called at 0x00659F68) on the creature's table: an existing entry raised by the
/// change, a newcomer added, the most hated first.
#[test]
fn update_threat_table_raises_an_entry_and_sorts_the_table() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(3.0)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(a, 5.0, 0.0), (b, 3.0, 0.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(4.0)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(b, 7.0, 0.0), (a, 5.0, 0.0)]);
}

/// The enemy is handed on unchecked (0x00659F5E): OBJECT_INVALID is an entry like any other.
#[test]
fn update_threat_table_takes_an_invalid_enemy_as_an_entry() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(OBJECT_INVALID), F(2.0)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(OBJECT_INVALID, 2.0, 0.0)]);
}

/// `GetCreatureById` (0x005D58C0 at 0x00659F49) finds no creature for a placeable or no object: the update is skipped
/// (0x00659F50) and the command still succeeds (0x00659F6D).
#[test]
fn update_threat_table_on_anything_not_a_creature_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert!(call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(c), F(2.0)]).is_empty());
    assert!(w.get(p).unwrap().creature.threat.is_empty());
    assert!(call(&mut w, c, UPDATE_THREAT_TABLE, &[O(OBJECT_INVALID), O(c), F(2.0)]).is_empty());
    assert!(w.get(c).unwrap().creature.threat.is_empty());
}

/// The handler pushes nothing (it returns 0 at 0x00659F6D with no StackPush), whether or not the creature is found.
#[test]
fn update_threat_table_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert!(call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(1.0)]).is_empty());
    assert!(call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(a), F(1.0)]).is_empty());
}

/// A creature with the table [(a, 5), (b, 4), (d, 3)], set as UpdateThreatTable leaves it, and the creatures a, b, d.
fn three_threats(w: &mut World) -> (u32, u32, u32, u32) {
    let c = creature(w);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    for (enemy, change) in [(a, 5.0), (b, 4.0), (d, 3.0)] {
        call(w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemy), F(change)]);
    }
    (c, a, b, d)
}

/// ClearEnemyThreat (0x00659F80) pops the creature (0x00659F95), then the enemy (0x00659FBC): the creature's table loses
/// the enemy's entry, and the enemy's own table is not touched.
#[test]
fn clear_enemy_threat_pops_the_creature_then_the_enemy() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(b), O(c), F(1.0)]);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(b)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(a, 5.0, 0.0), (d, 3.0, 0.0)]);
    assert_eq!(w.get(b).unwrap().creature.threat, [(c, 1.0, 0.0)]);
}

/// A failed pop (0x00659F9C, 0x00659FC3) answers -639 (0x00659F9E): the script fails and the table is kept.
#[test]
fn clear_enemy_threat_with_a_failed_pop_aborts_and_changes_nothing() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    let before = w.get(c).unwrap().creature.threat.clone();
    for args in [vec![O(c), I(1)], vec![I(1), O(a)]] {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CLEAR_ENEMY_THREAT,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
        assert_eq!(w.get(c).unwrap().creature.threat, before);
    }
    assert_eq!(before, [(a, 5.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)]);
}

/// `ThreatTable::RemoveAt` (0x00741840) erases the one entry and keeps the rest in their order, with no sort after; the
/// first entry erased leaves the second first.
#[test]
fn clear_enemy_threat_erases_the_entry_and_keeps_the_order() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(a)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(b, 4.0, 0.0), (d, 3.0, 0.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(0.0)]);
}

/// FindEntryIndex (0x00740D70) answers -1 for an enemy with no entry, and nothing is erased (0x00741910).
#[test]
fn clear_enemy_threat_of_an_enemy_with_no_entry_changes_nothing() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    let e = w.add(ObjectType::Creature, "e", "e", w.module(), Vec3::ZERO);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(e)]);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(OBJECT_INVALID)]);
    assert_eq!(
        w.get(c).unwrap().creature.threat,
        [(a, 5.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)]
    );
}

/// An entry for OBJECT_INVALID, which UpdateThreatTable makes unchecked, is found and erased like any other.
#[test]
fn clear_enemy_threat_erases_an_invalid_enemys_entry() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(OBJECT_INVALID), F(1.0)]);
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(OBJECT_INVALID)]);
    assert_eq!(
        w.get(c).unwrap().creature.threat,
        [(a, 5.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)]
    );
}

/// `GetCreatureById` (0x005D58C0 at 0x00659FCF) finds no creature for a placeable or no object: nothing is erased
/// (0x00659FD6) and the command still succeeds (0x00659FEB).
#[test]
fn clear_enemy_threat_on_anything_not_a_creature_changes_nothing() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().creature.threat = vec![(a, 1.0, 0.0)];
    assert!(call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(p), O(a)]).is_empty());
    assert_eq!(w.get(p).unwrap().creature.threat, [(a, 1.0, 0.0)]);
    assert!(call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(OBJECT_INVALID), O(a)]).is_empty());
    assert_eq!(
        w.get(c).unwrap().creature.threat,
        [(a, 5.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)]
    );
}

/// The handler pushes nothing (it returns 0 at 0x00659FEB with no StackPush), whether or not the creature is found.
#[test]
fn clear_enemy_threat_pushes_nothing() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert!(call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(a)]).is_empty());
    assert!(call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(p), O(a)]).is_empty());
}

/// GetThreatEnemy (0x0065A000) pops the creature (0x0065A016), then the index (0x0065A03E): the creature's own table is
/// read, not the enemy's, at the index given.
#[test]
fn get_threat_enemy_pops_the_creature_then_the_index() {
    let mut w = World::default();
    let (c, a, b, _) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(a), O(c), F(1.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(1)]), [O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(a), I(0)]), [O(c)]);
}

/// A failed pop (0x0065A01D, 0x0065A045) answers -639 (0x0065A01F): the script fails.
#[test]
fn get_threat_enemy_with_a_failed_pop_aborts() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    for args in [vec![O(c), F(0.0)], vec![I(0), I(0)]] {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: GET_THREAT_ENEMY,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }
}

/// ForScript_GetThreatEnemy (0x00740CC0) reads entry `index` (0x00740CF6): the most hated at 0, each entry's enemy in
/// the table's order after UpdateThreatTable's sort.
#[test]
fn get_threat_enemy_answers_the_enemy_at_the_index() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(a)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(1)]), [O(b)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(2)]), [O(d)]);
    // d raised past a: the sort puts it first.
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(d), F(10.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(d)]);
}

/// An index at or past the end, or negative (taken unsigned, `JNC` at 0x00740CEA), answers -1: OBJECT_INVALID.
#[test]
fn get_threat_enemy_out_of_range_answers_no_object() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    for i in [3, 4, 100, -1, i32::MIN] {
        assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(i)]), [O(OBJECT_INVALID)]);
    }
}

/// An empty table (no storage, 0x00740CCC; or a cleared one, its length 0 at 0x00740CEA) answers -1 at every index, 0 too.
#[test]
fn get_threat_enemy_of_an_empty_table_answers_no_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    for i in [0, 1, -1] {
        assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(i)]), [O(OBJECT_INVALID)]);
    }
    let (d, _, _, _) = three_threats(&mut w);
    call(&mut w, d, CLEAR_THREAT_TABLE, &[O(d)]);
    for i in [0, 1, -1] {
        assert_eq!(
            call(&mut w, d, GET_THREAT_ENEMY, &[O(d), I(i)]),
            [O(OBJECT_INVALID)],
            "cleared, {i}"
        );
    }
}

/// `GetCreatureById` (0x005D58C0 at 0x0065A052) finds no creature for a placeable or no object: the answer stays the -1
/// it starts at (0x0065A00E), OBJECT_INVALID.
#[test]
fn get_threat_enemy_of_anything_not_a_creature_answers_no_object() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(c), F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(p), I(0)]), [O(OBJECT_INVALID)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(OBJECT_INVALID), I(0)]),
        [O(OBJECT_INVALID)]
    );
}

/// One object is pushed (StackPushObject at 0x0065A077), found or not, and the command succeeds.
#[test]
fn get_threat_enemy_pushes_one_object() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]), [O(a)]);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(9)]).len(), 1);
    assert_eq!(call(&mut w, c, GET_THREAT_ENEMY, &[O(p), I(0)]).len(), 1);
}

/// GetThreatValueByIndex (0x0065A0A0) pops the creature (0x0065A0B5), then the index (0x0065A0DC): the creature's own
/// table is read, not the enemy's, at the index given.
#[test]
fn get_threat_value_by_index_pops_the_creature_then_the_index() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(a), O(c), F(1.5)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(4.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(a), I(0)]), [F(1.5)]);
}

/// A failed pop (0x0065A0BC, 0x0065A0E3) answers -639 (0x0065A0BE): the script fails.
#[test]
fn get_threat_value_by_index_with_a_failed_pop_aborts() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    for args in [vec![O(c), F(0.0)], vec![I(0), I(0)]] {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: GET_THREAT_VALUE_BY_INDEX,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }
}

/// ForScript_GetThreatValueByIndex (0x00740D10) answers entry `index`'s proximity term (+8) plus its stored threat (+4)
/// (0x00740D45-0x00740D4C), each index in the table's order.
#[test]
fn get_threat_value_by_index_answers_the_stored_threat_plus_proximity() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(4.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(2)]), [F(3.0)]);
    w.get_mut(c).unwrap().creature.threat = vec![(a, 5.0, 2.5), (b, 4.0, 0.25), (d, 0.0, 3.0)];
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(7.5)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(4.25)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(2)]), [F(3.0)]);
}

/// An index at or past the end, or negative (taken unsigned, `JNC` at 0x00740D3D), answers 0.0.
#[test]
fn get_threat_value_by_index_out_of_range_answers_zero() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    for i in [3, 4, 100, -1, i32::MIN] {
        assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(i)]), [F(0.0)]);
    }
}

/// An empty table (no storage, 0x00740D1F; or a cleared one, its length 0 at 0x00740D3D) answers 0.0 at every index, 0 too.
#[test]
fn get_threat_value_by_index_of_an_empty_table_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    for i in [0, 1, -1] {
        assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(i)]), [F(0.0)]);
    }
    let (d, _, _, _) = three_threats(&mut w);
    call(&mut w, d, CLEAR_THREAT_TABLE, &[O(d)]);
    for i in [0, 1, -1] {
        assert_eq!(
            call(&mut w, d, GET_THREAT_VALUE_BY_INDEX, &[O(d), I(i)]),
            [F(0.0)],
            "cleared, {i}"
        );
    }
}

/// `GetCreatureById` (0x005D58C0 at 0x0065A0F5) finds no creature for a placeable or no object: the answer stays the 0.0
/// it starts at (0x0065A0E8).
#[test]
fn get_threat_value_by_index_of_anything_not_a_creature_answers_zero() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(c), F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(p), I(0)]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(OBJECT_INVALID), I(0)]),
        [F(0.0)]
    );
}

/// One float is pushed (StackPushFloat at 0x0065A123), found or not, and the command succeeds.
#[test]
fn get_threat_value_by_index_pushes_one_float() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(9)]), [F(0.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(p), I(0)]), [F(0.0)]);
}

/// GetThreatValueByObjectID (0x0065A140) pops the creature (0x0065A155), then the enemy (0x0065A17C): the creature's own
/// table is searched for the enemy, not the enemy's for the creature.
#[test]
fn get_threat_value_by_object_id_pops_the_creature_then_the_enemy() {
    let mut w = World::default();
    let (c, a, b, _) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(b), O(c), F(1.5)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(b)]), [F(4.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(b), O(c)]), [F(1.5)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(a), O(c)]), [F(0.0)]);
}

/// A failed pop (0x0065A15C, 0x0065A183) answers -639 (0x0065A15E): the script fails.
#[test]
fn get_threat_value_by_object_id_with_a_failed_pop_aborts() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    for args in [vec![O(c), I(0)], vec![I(0), O(a)]] {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: GET_THREAT_VALUE_BY_OBJECT_ID,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }
}

/// ForScript_GetThreatValueByObjectID (0x00740FA0) answers the found entry's proximity term (+8) plus its stored threat
/// (+4) (0x00740FE2-0x00740FE9), wherever the entry sits.
#[test]
fn get_threat_value_by_object_id_answers_the_stored_threat_plus_proximity() {
    let mut w = World::default();
    let (c, a, b, d) = three_threats(&mut w);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(d)]), [F(3.0)]);
    w.get_mut(c).unwrap().creature.threat = vec![(a, 5.0, 2.5), (b, 4.0, 0.25), (d, 0.0, 3.0)];
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(7.5)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(b)]), [F(4.25)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(d)]), [F(3.0)]);
}

/// FindEntryIndex's -1 (JZ at 0x00740FBA) for an enemy with no entry answers 0.0; an empty table has none.
#[test]
fn get_threat_value_by_object_id_of_an_enemy_with_no_entry_answers_zero() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    let e = w.add(ObjectType::Creature, "e", "e", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(e)]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(OBJECT_INVALID)]),
        [F(0.0)]
    );
    let empty = creature(&mut w);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(empty), O(e)]),
        [F(0.0)]
    );
}

/// `ThreatTable::FindEntryIndex` (0x00740D70) walks the whole table and keeps the last match (0x00740DE5): of two entries
/// for one enemy, the later's stored plus proximity is answered, wherever it sits.
#[test]
fn get_threat_value_by_object_id_0x00740fa0_answers_the_last_entry_of_an_enemy_listed_twice() {
    let mut w = World::default();
    let (c, a, b, _) = three_threats(&mut w);
    w.get_mut(c).unwrap().creature.threat = vec![(a, 10.0, 1.0), (b, 4.0, 0.0), (a, 2.0, 0.5)];
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(2.5)]);
    w.get_mut(c).unwrap().creature.threat = vec![(a, 2.0, 0.5), (b, 4.0, 0.0), (a, 10.0, 1.0)];
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(11.0)]);
}

/// The id is matched as it is (0x00740DE1), with no lookup of its object: an entry for an id the world no longer has is
/// found and answered.
#[test]
fn get_threat_value_by_object_id_0x00740fa0_finds_the_entry_of_an_object_gone() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let gone = 0x7777;
    assert!(w.get(gone).is_none(), "fixture");
    w.get_mut(c).unwrap().creature.threat = vec![(a, 5.0, 0.0), (gone, 3.0, 0.25)];
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(gone)]),
        [F(3.25)]
    );
}

/// UpdateThreatTable's entry for OBJECT_INVALID, made unchecked, is found like any other.
#[test]
fn get_threat_value_by_object_id_finds_an_invalid_enemys_entry() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(OBJECT_INVALID), F(2.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(OBJECT_INVALID)]),
        [F(2.0)]
    );
}

/// `GetCreatureById` (0x005D58C0 at 0x0065A195) finds no creature for a placeable or no object: the answer stays the 0.0
/// it starts at (0x0065A188).
#[test]
fn get_threat_value_by_object_id_of_anything_not_a_creature_answers_zero() {
    let mut w = World::default();
    let (c, _, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(p), O(c), F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(p), O(c)]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(OBJECT_INVALID), O(c)]),
        [F(0.0)]
    );
}

/// One float is pushed (StackPushFloat at 0x0065A1C3), found or not, and the command succeeds.
#[test]
fn get_threat_value_by_object_id_pushes_one_float() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(p)]), [F(0.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(p), O(a)]), [F(0.0)]);
}

#[test]
fn tactics_counted_from_one_presets_loaded() {
    let mut w = World::default();
    let c = creature(&mut w);
    // #34: tactics are a follower's: in the pool, no rows yet.
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let entry = |i: i32| [O(c), I(i), I(1), I(2), I(3), I(4), I(5)];
    // No tactics yet: out of range, not set; the target object 0 out of range.
    call(&mut w, c, SET_TACTIC_ENTRY, &entry(1));
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(1)]), [O(0)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(1)]),
        [O(OBJECT_INVALID)]
    );
    // Two tactics: 1 and 2 taken, 0 and 3 not.
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(1)]);
    for i in 0..=3 {
        call(&mut w, c, SET_TACTIC_ENTRY, &entry(i));
    }
    let conditions: Vec<_> = (0..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]))
        .collect();
    assert_eq!(conditions, [[I(0)], [I(3)], [I(3)], [I(0)]]);
    // A row given no object answers its constructor's 0 (0x007AD310), both getters.
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(1)]), [O(0)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(1)]), [O(0)]);
    // Shrunk, the second is gone; a negative count changes nothing.
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(1), I(0)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(-1), I(0)]);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(2)]), [I(0)]);
    // A preset not added: nothing. Added: the tactics reset, enabled.
    call(&mut w, c, SET_TACTIC_PRESET_ID, &[O(c), I(8)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_PRESET_ID, &[O(c)]), [I(0)]);
    call(&mut w, c, ADD_TACTIC_PRESET_ID, &[O(c), I(8)]);
    call(&mut w, c, SET_TACTIC_PRESET_ID, &[O(c), I(8)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_PRESET_ID, &[O(c)]), [I(8)]);
    // Reset enabled, but IsTacticEnabled wants a target, a condition and a command too (#34).
    assert_eq!(call(&mut w, c, IS_TACTIC_ENABLED, &[O(c), I(1)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(0)]);
    // A placeable has none.
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(&mut w, c, SET_NUM_TACTICS, &[O(p), I(3), I(0)]);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(p)]), [I(0)]);
}

/// A pool creature with `n` tactics, each row SetTacticEntry'd with condition 3 (the scripts count from 1, EntryOf
/// 0x007ADCF0 hands GetEntryAt 0x007ADA40 the index less 1).
fn tactics_rows(n: i32) -> (World, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(n), I(0)]);
    for i in 1..=n {
        call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(i), I(1), I(2), I(3), I(4), I(5)]);
    }
    (w, c)
}

/// Whether the script's index reaches an entry: GetTacticConditionObject answers a row's ConditionID (0 as built,
/// 0x007AD310) and OBJECT_INVALID where EntryOf finds none.
fn has_entry(w: &mut World, c: u32, i: i32) -> bool {
    match call(w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(i)])[..] {
        [O(OBJECT_INVALID)] => false,
        [O(0)] => true,
        ref v => panic!("index {i}: {v:?}"),
    }
}

/// A pool creature whose rows' TargetIDs are 40, 41 and 42 in turn, restored as a save gives them.
fn target_rows(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let row = |t| Tactic {
        target_object: Some(t),
        ..Tactic::default()
    };
    let data = TacticsData {
        enabled: true,
        entries: vec![row(40), row(41), row(42)],
        ..TacticsData::default()
    };
    assert!(restore_tactics(w, c, data));
    c
}

/// GetTacticTargetObject pops the object, then the index (0x0066AE21, 0x0066AE41), and pushes one object
/// (0x0066AE78): the first argument is the creature, the second the index.
#[test]
fn get_tactic_target_object_0x0066ae10_pops_object_then_index_and_pushes_one_object() {
    let mut w = World::default();
    let c = target_rows(&mut w);
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(2)]), [O(41)]);
}

/// 0x0066AE52: the index less 1 is the row EntryOf reads; each index from 1 answers its own row's TargetID (+0x78).
#[test]
fn get_tactic_target_object_0x0066ae10_counts_rows_from_one() {
    let mut w = World::default();
    let c = target_rows(&mut w);
    let found: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(i)]))
        .collect();
    assert_eq!(found, [[O(40)], [O(41)], [O(42)]]);
}

/// A row SetTacticEntry wrote keeps the constructor's TargetID 0 (0x007AD310): object 0, not OBJECT_INVALID.
#[test]
fn get_tactic_target_object_0x0066ae10_unset_row_answers_object_zero() {
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(i)]),
            [O(0)],
            "index {i}"
        );
    }
}

/// No row at the index (EntryOf null, 0x0066AE65): ESI's 0 (0x0066AE1F) is pushed, for 0, a negative index and
/// one past the count alike (GetEntryAt's unsigned index), never OBJECT_INVALID.
#[test]
fn get_tactic_target_object_0x0066ae10_out_of_range_answers_object_zero() {
    let mut w = World::default();
    let c = target_rows(&mut w);
    for i in [0, -1, i32::MIN, 4, i32::MAX] {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(i)]),
            [O(0)],
            "index {i}"
        );
    }
}

/// No tactics object (PartyTactics::Of 0x007AD0D0 null): object 0 for a creature outside the pool, whatever rows its
/// data holds, for a placeable and for no object.
#[test]
fn get_tactic_target_object_0x0066ae10_without_tactics_object_answers_object_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = &mut w.get_mut(c).unwrap().creature;
    data.num_tactics = 1;
    data.tactics.insert(
        1,
        Tactic {
            target_object: Some(40),
            ..Tactic::default()
        },
    );
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(1)]), [O(0)]);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(p), I(1)]), [O(0)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(OBJECT_INVALID), I(1)]),
        [O(0)]
    );
}

/// A pool creature whose rows' Conditions are 10, 11 and 12 in turn, restored as a save gives them.
fn condition_rows(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let row = |condition| Tactic {
        condition,
        ..Tactic::default()
    };
    let data = TacticsData {
        enabled: true,
        entries: vec![row(10), row(11), row(12)],
        ..TacticsData::default()
    };
    assert!(restore_tactics(w, c, data));
    c
}

/// GetTacticCondition pops the object, then the index (0x0066AEB1, 0x0066AED1), and pushes one integer (0x0066AF0B).
#[test]
fn get_tactic_condition_0x0066aea0_pops_object_then_index_and_pushes_one_int() {
    let mut w = World::default();
    let c = condition_rows(&mut w);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(2)]), [I(11)]);
}

/// 0x0066AEE2: the index less 1 is the row EntryOf reads; each index from 1 answers its own row's Condition (+0x88),
/// a save's as SetTacticEntry's.
#[test]
fn get_tactic_condition_0x0066aea0_counts_rows_from_one() {
    let mut w = World::default();
    let c = condition_rows(&mut w);
    let found: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]))
        .collect();
    assert_eq!(found, [[I(10)], [I(11)], [I(12)]]);
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]),
            [I(3)],
            "index {i}"
        );
    }
}

/// No row at the index (EntryOf null, 0x0066AEF5): ESI's 0 (0x0066AEAF), for 0, a negative index and one past the
/// count alike (GetEntryAt's unsigned index).
#[test]
fn get_tactic_condition_0x0066aea0_out_of_range_answers_zero() {
    let mut w = World::default();
    let c = condition_rows(&mut w);
    for i in [0, -1, i32::MIN, 4, i32::MAX] {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]),
            [I(0)],
            "index {i}"
        );
    }
}

/// No tactics object (PartyTactics::Of 0x007AD0D0 null): 0 for a creature outside the pool, whatever rows its data
/// holds, for a placeable and for no object.
#[test]
fn get_tactic_condition_0x0066aea0_without_tactics_object_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = &mut w.get_mut(c).unwrap().creature;
    data.num_tactics = 1;
    data.tactics.insert(
        1,
        Tactic {
            condition: 10,
            ..Tactic::default()
        },
    );
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(0)]);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(p), I(1)]), [I(0)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_CONDITION, &[O(OBJECT_INVALID), I(1)]),
        [I(0)]
    );
}

/// A pool creature whose rows' ConditionIDs are 50, 51 and 52 in turn, restored as a save gives them.
fn condition_object_rows(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let row = |o| Tactic {
        condition_object: Some(o),
        ..Tactic::default()
    };
    let data = TacticsData {
        enabled: true,
        entries: vec![row(50), row(51), row(52)],
        ..TacticsData::default()
    };
    assert!(restore_tactics(w, c, data));
    c
}

/// GetTacticConditionObject pops the object, then the index (0x0066AF42, 0x0066AF62), and pushes one object
/// (0x0066AF9C).
#[test]
fn get_tactic_condition_object_0x0066af30_pops_object_then_index_and_pushes_one_object() {
    let mut w = World::default();
    let c = condition_object_rows(&mut w);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(2)]), [O(51)]);
}

/// 0x0066AF73: the index less 1 is the row EntryOf reads; each index from 1 answers its own row's ConditionID (+0x98).
#[test]
fn get_tactic_condition_object_0x0066af30_counts_rows_from_one() {
    let mut w = World::default();
    let c = condition_object_rows(&mut w);
    let found: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(i)]))
        .collect();
    assert_eq!(found, [[O(50)], [O(51)], [O(52)]]);
}

/// A row SetTacticEntry wrote keeps the constructor's ConditionID 0 (0x007AD310): object 0, not OBJECT_INVALID.
#[test]
fn get_tactic_condition_object_0x0066af30_unset_row_answers_object_zero() {
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(i)]),
            [O(0)],
            "index {i}"
        );
    }
}

/// No row at the index (EntryOf null, 0x0066AF86): ESI's -1 (0x0066AF3F), OBJECT_INVALID, for 0, a negative index
/// and one past the count alike (GetEntryAt's unsigned index).
#[test]
fn get_tactic_condition_object_0x0066af30_out_of_range_answers_object_invalid() {
    let mut w = World::default();
    let c = condition_object_rows(&mut w);
    for i in [0, -1, i32::MIN, 4, i32::MAX] {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(i)]),
            [O(OBJECT_INVALID)],
            "index {i}"
        );
    }
}

/// No tactics object (PartyTactics::Of 0x007AD0D0 null): OBJECT_INVALID for a creature outside the pool, whatever
/// rows its data holds, for a placeable and for no object.
#[test]
fn get_tactic_condition_object_0x0066af30_without_tactics_object_answers_object_invalid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = &mut w.get_mut(c).unwrap().creature;
    data.num_tactics = 1;
    data.tactics.insert(
        1,
        Tactic {
            condition_object: Some(50),
            ..Tactic::default()
        },
    );
    assert_eq!(
        call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(1)]),
        [O(OBJECT_INVALID)]
    );
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(p), I(1)]),
        [O(OBJECT_INVALID)]
    );
    assert_eq!(
        call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(OBJECT_INVALID), I(1)]),
        [O(OBJECT_INVALID)]
    );
}

/// A pool creature whose rows' Commands are 20, 21 and 22 in turn, restored as a save gives them.
fn command_rows(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let row = |command| Tactic {
        command,
        ..Tactic::default()
    };
    let data = TacticsData {
        enabled: true,
        entries: vec![row(20), row(21), row(22)],
        ..TacticsData::default()
    };
    assert!(restore_tactics(w, c, data));
    c
}

/// GetTacticCommand pops the object, then the index (0x0066AFD1, 0x0066AFF1), and pushes one integer (0x0066B02B).
#[test]
fn get_tactic_command_0x0066afc0_pops_object_then_index_and_pushes_one_int() {
    let mut w = World::default();
    let c = command_rows(&mut w);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(2)]), [I(21)]);
}

/// 0x0066B002: the index less 1 is the row EntryOf reads; each index from 1 answers its own row's Command (+0xA8), a
/// save's as SetTacticEntry's.
#[test]
fn get_tactic_command_0x0066afc0_counts_rows_from_one() {
    let mut w = World::default();
    let c = command_rows(&mut w);
    let found: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(i)]))
        .collect();
    assert_eq!(found, [[I(20)], [I(21)], [I(22)]]);
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(i)]), [I(4)], "index {i}");
    }
}

/// No row at the index (EntryOf null, 0x0066B015): ESI's 0 (0x0066AFCF), for 0, a negative index and one past the
/// count alike (GetEntryAt's unsigned index).
#[test]
fn get_tactic_command_0x0066afc0_out_of_range_answers_zero() {
    let mut w = World::default();
    let c = command_rows(&mut w);
    for i in [0, -1, i32::MIN, 4, i32::MAX] {
        assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(i)]), [I(0)], "index {i}");
    }
}

/// No tactics object (PartyTactics::Of 0x007AD0D0 null): 0 for a creature outside the pool, whatever rows its data
/// holds, for a placeable and for no object.
#[test]
fn get_tactic_command_0x0066afc0_without_tactics_object_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = &mut w.get_mut(c).unwrap().creature;
    data.num_tactics = 1;
    data.tactics.insert(
        1,
        Tactic {
            command: 20,
            ..Tactic::default()
        },
    );
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(1)]), [I(0)]);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(p), I(1)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(OBJECT_INVALID), I(1)]), [I(0)]);
}

/// A pool creature whose rows' CommandParams are 30, 31 and 32 in turn, restored as a save gives them.
fn param_rows(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let row = |param| Tactic {
        param,
        ..Tactic::default()
    };
    let data = TacticsData {
        enabled: true,
        entries: vec![row(30), row(31), row(32)],
        ..TacticsData::default()
    };
    assert!(restore_tactics(w, c, data));
    c
}

/// GetTacticCommandParam pops the object, then the index (0x0066B061, 0x0066B081), and pushes one integer
/// (0x0066B0BB).
#[test]
fn get_tactic_command_param_0x0066b050_pops_object_then_index_and_pushes_one_int() {
    let mut w = World::default();
    let c = param_rows(&mut w);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(2)]), [I(31)]);
}

/// 0x0066B092: the index less 1 is the row EntryOf reads; each index from 1 answers its own row's CommandParam
/// (+0xB8), a save's as SetTacticEntry's.
#[test]
fn get_tactic_command_param_0x0066b050_counts_rows_from_one() {
    let mut w = World::default();
    let c = param_rows(&mut w);
    let found: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(i)]))
        .collect();
    assert_eq!(found, [[I(30)], [I(31)], [I(32)]]);
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(i)]),
            [I(5)],
            "index {i}"
        );
    }
}

/// No row at the index (EntryOf null, 0x0066B0A5): ESI's 0 (0x0066B05F), for 0, a negative index and one past the
/// count alike (GetEntryAt's unsigned index).
#[test]
fn get_tactic_command_param_0x0066b050_out_of_range_answers_zero() {
    let mut w = World::default();
    let c = param_rows(&mut w);
    for i in [0, -1, i32::MIN, 4, i32::MAX] {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(i)]),
            [I(0)],
            "index {i}"
        );
    }
}

/// No tactics object (PartyTactics::Of 0x007AD0D0 null): 0 for a creature outside the pool, whatever rows its data
/// holds, for a placeable and for no object.
#[test]
fn get_tactic_command_param_0x0066b050_without_tactics_object_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = &mut w.get_mut(c).unwrap().creature;
    data.num_tactics = 1;
    data.tactics.insert(
        1,
        Tactic {
            param: 30,
            ..Tactic::default()
        },
    );
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(c), I(1)]), [I(0)]);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(p), I(1)]), [I(0)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_COMMAND_PARAM, &[O(OBJECT_INVALID), I(1)]),
        [I(0)]
    );
}

/// GetEntryAt (0x007ADA40): an index below the count gives that row (0x007ADA82): every one of 1..=count through
/// EntryOf, each its own row.
#[test]
fn get_entry_at_gives_the_row_below_the_count() {
    let (mut w, c) = tactics_rows(3);
    for i in 1..=3 {
        assert!(has_entry(&mut w, c, i), "index {i}");
        assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]), [I(3)]);
    }
    // Each index its own row: the second changed alone.
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(1), I(2), I(7), I(4), I(5)]);
    let conditions: Vec<_> = (1..=3)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]))
        .collect();
    assert_eq!(conditions, [[I(3)], [I(7)], [I(3)]]);
}

/// GetEntryAt: an index at or past the count gives none (JNC at 0x007ADA64): no entry read, none written.
#[test]
fn get_entry_at_past_the_count_has_none() {
    let (mut w, c) = tactics_rows(2);
    for i in [3, 4, i32::MAX] {
        assert!(!has_entry(&mut w, c, i), "index {i}");
        call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(i), I(1), I(2), I(7), I(4), I(5)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]), [I(0)]);
    }
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
    let conditions: Vec<_> = (1..=2)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]))
        .collect();
    assert_eq!(conditions, [[I(3)], [I(3)]]);
}

/// GetEntryAt's compare is unsigned (JNC at 0x007ADA64): EntryOf's index 0 or below wraps past the end, no entry, and
/// no row is written in its place.
#[test]
fn get_entry_at_is_unsigned_so_index_zero_and_below_have_none() {
    let (mut w, c) = tactics_rows(2);
    for i in [0, -1, i32::MIN] {
        assert!(!has_entry(&mut w, c, i), "index {i}");
        call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(i), I(1), I(2), I(7), I(4), I(5)]);
        assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]), [I(0)]);
    }
    let conditions: Vec<_> = (1..=2)
        .map(|i| call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(i)]))
        .collect();
    assert_eq!(conditions, [[I(3)], [I(3)]]);
}

/// GetEntryAt: an empty list (no buffer, JZ at 0x007ADA53) gives none for any index.
#[test]
fn get_entry_at_of_an_empty_list_has_none() {
    let (mut w, c) = tactics_rows(0);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
    for i in [0, 1, 2] {
        assert!(!has_entry(&mut w, c, i), "index {i}");
    }
    // Emptied after it had rows: none again.
    let (mut w, c) = tactics_rows(2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(0), I(0)]);
    assert!(!has_entry(&mut w, c, 1));
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(1), I(1), I(2), I(7), I(4), I(5)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(0)]);
}

/// IsTacticEnabled (0x0066ACC0) of row `i` of `o`, asked by `c`.
fn tactic_enabled(w: &mut World, c: u32, o: u32, i: i32) -> Vec<Value> {
    call(w, c, IS_TACTIC_ENABLED, &[O(o), I(i)])
}

/// IsTacticEnabled (0x0066ACC0) pops the object (0x0066ACD1), then the index (0x0066ACF1), and pushes one int
/// (0x0066AD64): 1 for an enabled row whose target type (+0x68), condition (+0x88) and command (+0xA8) are all set.
#[test]
fn is_tactic_enabled_answers_1_for_an_enabled_row_with_target_condition_and_command() {
    let (mut w, c) = tactics_rows(2);
    for i in 1..=2 {
        assert_eq!(tactic_enabled(&mut w, c, c, i), [I(1)], "index {i}");
    }
}

/// IsTacticEnabled (0x0066ACC0): the row's enabled byte (+0x58, 0x0066AD53) is ANDed in (0x0066AD5B): a disabled row
/// answers 0 though its target type, condition and command are set, and only that row.
#[test]
fn is_tactic_enabled_answers_0_for_a_disabled_row() {
    let (mut w, c) = tactics_rows(2);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(0), I(2), I(3), I(4), I(5)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(2)]), [I(3)]);
    assert_eq!(tactic_enabled(&mut w, c, c, 2), [I(0)]);
    assert_eq!(tactic_enabled(&mut w, c, c, 1), [I(1)]);
}

/// IsTacticEnabled (0x0066ACC0): an enabled row with its target type, condition or command 0 answers 0, each alone
/// enough (the tests of +0xA8 at 0x0066AD27, +0x88 at 0x0066AD38, +0x68 at 0x0066AD48).
#[test]
fn is_tactic_enabled_answers_0_when_target_condition_or_command_is_0() {
    for (target, condition, command) in [(0, 3, 4), (2, 0, 4), (2, 3, 0), (0, 0, 0)] {
        let (mut w, c) = tactics_rows(1);
        let t = w.get_mut(c).unwrap().creature.tactics.get_mut(&1).unwrap();
        (t.target_type, t.condition, t.command) = (target, condition, command);
        assert!(t.enabled);
        assert_eq!(
            tactic_enabled(&mut w, c, c, 1),
            [I(0)],
            "target {target}, condition {condition}, command {command}"
        );
    }
}

/// IsTacticEnabled (0x0066ACC0) hands EntryOf (0x007ADCF0) the index less 1 (0x0066AD02): rows count from 1, and 0, a
/// negative index or one past the count finds no row (0x0066AD18) and answers 0, a set row beside them answering 1.
#[test]
fn is_tactic_enabled_counts_from_1_and_answers_0_where_there_is_no_row() {
    let (mut w, c) = tactics_rows(2);
    assert_eq!(tactic_enabled(&mut w, c, c, 1), [I(1)]);
    assert_eq!(tactic_enabled(&mut w, c, c, 2), [I(1)]);
    for i in [0, -1, i32::MIN, 3, i32::MAX] {
        assert_eq!(tactic_enabled(&mut w, c, c, i), [I(0)], "index {i}");
    }
}

/// IsTacticEnabled (0x0066ACC0): an object with no tactics object (`PartyTactics::Of` 0x007AD0D0 in EntryOf) answers 0:
/// a creature out of the party pool even with an enabled, filled row, a placeable and no object. The same creature put in
/// the pool answers its row.
#[test]
fn is_tactic_enabled_answers_0_for_an_object_with_no_tactics() {
    let mut w = World::default();
    let c = creature(&mut w);
    let o = w.get_mut(c).unwrap();
    o.creature.num_tactics = 1;
    o.creature.tactics.insert(
        1,
        Tactic {
            enabled: true,
            target_type: 2,
            condition: 3,
            command: 4,
            ..Tactic::default()
        },
    );
    assert_eq!(tactic_enabled(&mut w, c, c, 1), [I(0)], "out of the pool");
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(tactic_enabled(&mut w, c, o, 1), [I(0)], "object {o}");
    }
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    assert_eq!(tactic_enabled(&mut w, c, c, 1), [I(1)], "in the pool");
}

/// IsTacticEnabled (0x0066ACC0) reads only the row: the party AI switched off (which GetNumTactics answers 0 for) leaves
/// an enabled row answering 1.
#[test]
fn is_tactic_enabled_ignores_the_party_ai_switch() {
    let (mut w, c) = tactics_rows(1);
    w.get_mut(c).unwrap().creature.party_ai_off = true;
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
    assert_eq!(tactic_enabled(&mut w, c, c, 1), [I(1)]);
}

/// GetTacticTargetType (0x0066AD80) of row `i` of `o`, asked by `c`.
fn tactic_target_type(w: &mut World, c: u32, o: u32, i: i32) -> Vec<Value> {
    call(w, c, GET_TACTIC_TARGET_TYPE, &[O(o), I(i)])
}

/// GetTacticTargetType (0x0066AD80) pops the object (0x0066AD91), then the index (0x0066ADB1), and pushes one int
/// (0x0066ADE8): the row's target type (+0x68, 0x0066ADD7) as SetTacticEntry set it.
#[test]
fn get_tactic_target_type_pops_object_then_index_and_pushes_the_rows_target_type() {
    let (mut w, c) = tactics_rows(1);
    assert_eq!(tactic_target_type(&mut w, c, c, 1), [I(2)]);
}

/// GetTacticTargetType (0x0066AD80) reads +0x68 alone: a disabled row answers its target type too, and each index its own
/// row's.
#[test]
fn get_tactic_target_type_answers_each_rows_own_whether_enabled_or_not() {
    let (mut w, c) = tactics_rows(3);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(0), I(6), I(3), I(4), I(5)]);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(3), I(1), I(9), I(3), I(4), I(5)]);
    let types: Vec<_> = (1..=3).map(|i| tactic_target_type(&mut w, c, c, i)).collect();
    assert_eq!(types, [[I(2)], [I(6)], [I(9)]]);
    assert_eq!(call(&mut w, c, IS_TACTIC_ENABLED, &[O(c), I(2)]), [I(0)]);
}

/// GetTacticTargetType (0x0066AD80) hands EntryOf (0x007ADCF0) the index less 1 (0x0066ADC2): rows count from 1, and 0, a
/// negative index or one past the count finds no row (0x0066ADD5) and answers the 0 it starts with (0x0066AD8F).
#[test]
fn get_tactic_target_type_counts_from_1_and_answers_0_where_there_is_no_row() {
    let (mut w, c) = tactics_rows(2);
    assert_eq!(tactic_target_type(&mut w, c, c, 1), [I(2)]);
    assert_eq!(tactic_target_type(&mut w, c, c, 2), [I(2)]);
    for i in [0, -1, i32::MIN, 3, i32::MAX] {
        assert_eq!(tactic_target_type(&mut w, c, c, i), [I(0)], "index {i}");
    }
}

/// GetTacticTargetType (0x0066AD80): an object with no tactics object (`PartyTactics::Of` 0x007AD0D0 in EntryOf) answers
/// 0: a creature out of the party pool even with a row, a placeable and no object. Put in the pool, it answers its row.
#[test]
fn get_tactic_target_type_answers_0_for_an_object_with_no_tactics() {
    let mut w = World::default();
    let c = creature(&mut w);
    let o = w.get_mut(c).unwrap();
    o.creature.num_tactics = 1;
    o.creature.tactics.insert(
        1,
        Tactic {
            enabled: true,
            target_type: 7,
            condition: 3,
            command: 4,
            ..Tactic::default()
        },
    );
    assert_eq!(tactic_target_type(&mut w, c, c, 1), [I(0)], "out of the pool");
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(tactic_target_type(&mut w, c, o, 1), [I(0)], "object {o}");
    }
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    assert_eq!(tactic_target_type(&mut w, c, c, 1), [I(7)], "in the pool");
}

/// What the script commands read of the row EntryOf gives (or 0 for none): Enabled, Condition, Command,
/// CommandParam.
fn row_read(w: &mut World, c: u32, o: u32, i: i32) -> Vec<Value> {
    [
        IS_TACTIC_ENABLED,
        GET_TACTIC_CONDITION,
        GET_TACTIC_COMMAND,
        GET_TACTIC_COMMAND_PARAM,
    ]
    .into_iter()
    .flat_map(|f| call(w, c, f, &[O(o), I(i)]))
    .collect()
}

/// EntryOf (0x007ADCF0): an id that is no creature has no tactics object (Of 0x007AD0D0 finds no creature, JZ at
/// 0x007ADD02): no entry, whatever the index; a placeable and an id of nothing alike.
#[test]
fn entry_of_an_object_not_a_creature_has_none() {
    let (mut w, c) = tactics_rows(2);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("follower_state", 2);
    for o in [p, 9999, OBJECT_INVALID] {
        for i in [0, 1, 2] {
            assert!(!has_entry(&mut w, o, i), "object {o} index {i}");
            assert_eq!(
                row_read(&mut w, c, o, i),
                [I(0), I(0), I(0), I(0)],
                "object {o} index {i}"
            );
        }
        call(&mut w, c, SET_TACTIC_ENTRY, &[O(o), I(1), I(1), I(2), I(7), I(4), I(5)]);
    }
    // The creature's own rows are not reached through another id.
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(3)]);
}

/// EntryOf: a creature without a tactics object (+0xC00 null: one out of the pool) has no entry, even at an index its
/// count would hold (JZ at 0x007ADD02).
#[test]
fn entry_of_a_creature_without_tactics_has_none() {
    let (mut w, c) = tactics_rows(2);
    assert_eq!(row_read(&mut w, c, c, 1), [I(1), I(3), I(4), I(5)]);
    // Out of the pool: the rows the creature kept are not reached.
    w.get_mut(c).unwrap().state.insert("follower_state", 0);
    for i in [0, 1, 2] {
        assert!(!has_entry(&mut w, c, i), "index {i}");
        assert_eq!(row_read(&mut w, c, c, i), [I(0), I(0), I(0), I(0)], "index {i}");
    }
    // Nor written: back in the pool, the row is as it was.
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(1), I(1), I(2), I(7), I(4), I(5)]);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION, &[O(c), I(1)]), [I(3)]);
}

/// EntryOf hands GetEntryAt the index as it is given (0x007ADD04-0x007ADD0B); the script commands take 1 off first
/// (0x0066AEE2), so every reader and SetTacticEntry reach rows 1..=count and none at 0 or past it.
#[test]
fn entry_of_reaches_the_rows_one_to_the_count_for_every_command() {
    let (mut w, c) = tactics_rows(2);
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(1), I(2), I(7), I(8), I(9)]);
    assert_eq!(row_read(&mut w, c, c, 1), [I(1), I(3), I(4), I(5)]);
    assert_eq!(row_read(&mut w, c, c, 2), [I(1), I(7), I(8), I(9)]);
    for i in [0, 3] {
        assert!(!has_entry(&mut w, c, i), "index {i}");
        assert_eq!(row_read(&mut w, c, c, i), [I(0), I(0), I(0), I(0)], "index {i}");
        call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(i), I(1), I(2), I(6), I(6), I(6)]);
        assert_eq!(row_read(&mut w, c, c, i), [I(0), I(0), I(0), I(0)], "index {i}");
    }
    assert_eq!(row_read(&mut w, c, c, 1), [I(1), I(3), I(4), I(5)]);
    assert_eq!(row_read(&mut w, c, c, 2), [I(1), I(7), I(8), I(9)]);
}

/// A pool creature with `n` tactics, row `i` given the item tag `tag{i}` (+0x128, as a load or the item refresh
/// writes it).
fn tagged_rows(n: i32) -> (World, u32) {
    let (mut w, c) = tactics_rows(n);
    for i in 1..=n {
        w.get_mut(c).unwrap().creature.tactics.entry(i).or_default().item_tag = format!("tag{i}");
    }
    (w, c)
}

fn item_tag(w: &mut World, o: u32, i: i32) -> Vec<Value> {
    call(w, o, GET_TACTIC_COMMAND_ITEM_TAG, &[O(o), I(i)])
}

/// GetTacticCommandItemTag (0x006614F0): pops the object (0x0066153F), then the index (0x0066156B), and leaves exactly
/// one string (0x006615AB) on the stack, found or not.
#[test]
fn get_tactic_command_item_tag_pops_object_then_index_and_pushes_one_string() {
    let (mut w, c) = tagged_rows(2);
    assert_eq!(item_tag(&mut w, c, 1), [Value::String("tag1".into())]);
    assert_eq!(item_tag(&mut w, c, 5), [Value::String(String::new().into())]);
}

/// A pool creature's row within its count answers that row's item tag, as it is (0x00661591-0x0066159B).
#[test]
fn get_tactic_command_item_tag_answers_the_rows_item_tag() {
    let (mut w, c) = tagged_rows(3);
    w.get_mut(c).unwrap().creature.tactics.get_mut(&2).unwrap().item_tag = "Gen_IM_Potion".into();
    assert_eq!(item_tag(&mut w, c, 2), [Value::String("Gen_IM_Potion".into())]);
    assert_eq!(item_tag(&mut w, c, 3), [Value::String("tag3".into())]);
}

/// The index counts from 1 (SUB EAX,1 at 0x0066157C before EntryOf): 1 is the first row, not the second.
#[test]
fn get_tactic_command_item_tag_counts_the_index_from_one() {
    let (mut w, c) = tagged_rows(2);
    assert_eq!(item_tag(&mut w, c, 1), [Value::String("tag1".into())]);
    assert_eq!(item_tag(&mut w, c, 2), [Value::String("tag2".into())]);
}

/// EntryOf finds no row at 0, below it (taken unsigned) or past the count: the empty string built at 0x00661527.
#[test]
fn get_tactic_command_item_tag_out_of_range_answers_the_empty_string() {
    let (mut w, c) = tagged_rows(2);
    for i in [0, -1, i32::MIN, 3, i32::MAX] {
        assert_eq!(
            item_tag(&mut w, c, i),
            [Value::String(String::new().into())],
            "index {i}"
        );
    }
}

/// No tactics object (out of the pool), not a creature, or no object: EntryOf null (JZ at 0x0066158F), the empty
/// string, even where the creature keeps a tagged row.
#[test]
fn get_tactic_command_item_tag_without_a_tactics_object_answers_the_empty_string() {
    let (mut w, c) = tagged_rows(2);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("follower_state", 2);
    for o in [p, 9999, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, c, GET_TACTIC_COMMAND_ITEM_TAG, &[O(o), I(1)]),
            [Value::String(String::new().into())],
            "object {o}"
        );
    }
    w.get_mut(c).unwrap().state.insert("follower_state", 0);
    assert_eq!(item_tag(&mut w, c, 1), [Value::String(String::new().into())]);
}

/// SetTacticEntry writes none of +0x128: a row it set, never given an item, answers the empty string, and one given a
/// tag keeps it through a later SetTacticEntry.
#[test]
fn get_tactic_command_item_tag_of_a_row_given_no_item_is_empty() {
    let (mut w, c) = tactics_rows(2);
    assert_eq!(item_tag(&mut w, c, 1), [Value::String(String::new().into())]);
    w.get_mut(c).unwrap().creature.tactics.get_mut(&2).unwrap().item_tag = "kept".into();
    call(&mut w, c, SET_TACTIC_ENTRY, &[O(c), I(2), I(1), I(2), I(7), I(4), I(5)]);
    assert_eq!(item_tag(&mut w, c, 2), [Value::String("kept".into())]);
}

/// The handler only reads: the rows are as they were after it, for an index in range and out of it.
#[test]
fn get_tactic_command_item_tag_changes_nothing() {
    let (mut w, c) = tagged_rows(2);
    let before = tactics_of(&w, c);
    for i in [0, 1, 2, 3] {
        item_tag(&mut w, c, i);
    }
    assert_eq!(tactics_of(&w, c), before);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
}

/// GetWeaponStrengthModifier's case (0x2BD) in `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0) gates its call to
/// `CCCreature::GetHandWeaponStrengthModifier` (0x006A8770) on `GetCreatureById(0xFFFFFFFF)`, a target it never popped
/// and so never finds: a creature with weapons in both hands answers the handler's default -0.1 (0x00B0839C) for
/// either hand, never the hand's StrengthModifier nor that function's 0.0.
#[test]
fn a_creature_holding_weapons_gets_the_default_strength_modifier_for_either_hand() {
    let mut w = World::default();
    let c = creature(&mut w);
    let main = item(&mut w, c, false);
    let off = item(&mut w, c, false);
    let o = w.get_mut(c).unwrap();
    o.inventory.retain(|&x| x != main && x != off);
    o.equipped.insert(crate::game::items::SLOT_MAIN, main);
    o.equipped.insert(crate::game::items::SLOT_OFFHAND, off);
    for hand in [0, 1, 2] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_STRENGTH_MODIFIER, &[O(c), I(hand)]),
            [F(-0.1)],
            "hand {hand}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponAttackRating's case (0x2B5): an attacker that is no creature
/// (`GetCreatureById` 0x005D58C0 answers none; the skip at 0x0066A43E) keeps the handler's float default, -0.1
/// (0x00B0839C): a placeable, an item and no object alike, whatever the hand. One float is pushed.
#[test]
fn get_weapon_combat_stat_attack_rating_of_no_creature_is_the_default() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let i = item(&mut w, c, false);
    for o in [p, i, OBJECT_INVALID] {
        for hand in [1, 0] {
            assert_eq!(
                call(&mut w, c, GET_WEAPON_ATTACK_RATING, &[O(o), I(hand)]),
                [F(WEAPON_DEFAULT)],
                "object {o}, hand {hand}"
            );
        }
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponAttackRating's case: a creature with an empty hand answers
/// `CCCreature::GetWeaponCombatRating`'s 0.0 (FLDZ at 0x006A8683), not the handler's -0.1: the creature reaches the call.
#[test]
fn get_weapon_combat_stat_attack_rating_of_a_creature_with_empty_hands_is_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    for hand in [1, 0] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(hand)]),
            [F(0.0)],
            "hand {hand}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponBaseDamage's case (699): an int is pushed (0x0066A486), -1
/// for an attacker that is no creature (EDI set to -1 at 0x0066A3C8, the call skipped at 0x0066A46F).
#[test]
fn get_weapon_combat_stat_base_damage_is_an_int_minus_1_for_no_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_BASE_DAMAGE, &[O(o), I(1)]),
            [I(-1)],
            "object {o}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponBaseDamage's case: a creature reaches
/// `CCCreature::GetWeaponBaseDamage` (the call at 0x0066A478), whose empty hand answers the int 0 (0x006A86FD), not the
/// handler's -1.
#[test]
fn get_weapon_combat_stat_base_damage_of_a_creature_with_empty_hands_is_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    for hand in [1, 0] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_BASE_DAMAGE, &[O(c), I(hand)]),
            [I(0)],
            "hand {hand}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), DEPRECATED_GetCreatureStrengthModifier's case (700, 0x0066A490): only
/// the object popped, one int pushed: 0 for a creature (its attribute at +0x7C4 set, 0x0066A4A3), -1 for a placeable or no
/// object (EDI's -1).
#[test]
fn get_weapon_combat_stat_deprecated_strength_modifier_is_0_for_a_creature_else_minus_1() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(
        call(&mut w, c, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, &[O(c)]),
        [I(0)]
    );
    for o in [p, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, c, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, &[O(o)]),
            [I(-1)],
            "object {o}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponStrengthModifier's case (0x2BD): no creature either answers
/// the default -0.1, as a creature does (the target looked up at 0x0066A4D1 is handle -1, never found).
#[test]
fn get_weapon_combat_stat_strength_modifier_of_no_creature_is_the_default_too() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [c, p, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_STRENGTH_MODIFIER, &[O(o), I(1)]),
            [F(WEAPON_DEFAULT)],
            "object {o}"
        );
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponArmorPenetration's case (0x2BF): the attacker, then the
/// target object (0x0066A4F7), then the hand (0x0066A50B). Either one no creature (the tests at 0x0066A533 and 0x0066A537)
/// keeps the default -0.1; two creatures reach `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0), whose empty hand
/// answers 0.0, the creature itself a target as well as another.
#[test]
fn get_weapon_combat_stat_armour_penetration_needs_a_creature_attacker_and_target() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for (attacker, target) in [(c, p), (p, c), (c, OBJECT_INVALID), (OBJECT_INVALID, c), (p, p)] {
        assert_eq!(
            call(&mut w, c, GET_WEAPON_ARMOR_PENETRATION, &[O(attacker), O(target), I(1)]),
            [F(WEAPON_DEFAULT)],
            "attacker {attacker}, target {target}"
        );
    }
    for target in [c, d] {
        for hand in [1, 0] {
            assert_eq!(
                call(&mut w, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(target), I(hand)]),
                [F(0.0)],
                "target {target}, hand {hand}"
            );
        }
    }
}

#[test]
fn rank_strength_permanent_death_and_the_cast_record() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(
        call(&mut w, c, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, &[O(c)]),
        [I(0)]
    );
    assert_eq!(
        call(&mut w, c, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, &[O(p)]),
        [I(-1)]
    );
    assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(p)]), [I(0)]);
    // GetWeaponStrengthModifier: -0.1 always, the handler's default; 693 and 703 keep it for
    // an attacker or (703) a target that is no creature, 699 its -1.
    assert_eq!(call(&mut w, c, GET_WEAPON_STRENGTH_MODIFIER, &[O(c), I(1)]), [F(-0.1)]);
    assert_eq!(call(&mut w, c, GET_WEAPON_STRENGTH_MODIFIER, &[O(p), I(0)]), [F(-0.1)]);
    assert_eq!(call(&mut w, c, GET_WEAPON_ATTACK_RATING, &[O(p), I(1)]), [F(-0.1)]);
    assert_eq!(
        call(&mut w, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(p), I(1)]),
        [F(-0.1)]
    );
    assert_eq!(
        call(&mut w, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(c), I(1)]),
        [F(0.0)]
    );
    assert_eq!(call(&mut w, c, GET_WEAPON_BASE_DAMAGE, &[O(p), I(1)]), [I(-1)]);
    // GetCanDiePermanently: not for a placeable, nor a member of the pool out of the party.
    assert_eq!(call(&mut w, c, GET_CAN_DIE_PERMANENTLY, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_CAN_DIE_PERMANENTLY, &[O(p)]), [I(0)]);
    call(&mut w, c, SET_FOLLOWER_STATE, &[O(c), I(2)]);
    assert_eq!(call(&mut w, c, GET_CAN_DIE_PERMANENTLY, &[O(c)]), [I(0)]);
    // SetAbilityResult: nothing with no command under way; else the record, which the impact
    // gives back in its int 1.
    call(&mut w, c, SET_ABILITY_RESULT, &[O(c), I(3), I(1)]);
    assert_eq!(w.get(c).unwrap().creature.cast, CastRecord::RESET);
    w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        ints: vec![10500],
        ..Default::default()
    });
    call(&mut w, c, SET_ABILITY_RESULT, &[O(c), I(3), I(1)]);
    let record = w.get(c).unwrap().creature.cast;
    assert_eq!(
        record,
        CastRecord {
            ability: 10500,
            target: OBJECT_INVALID,
            resistance: 3,
            hits: 1,
            projectile_target: 1,
            ..CastRecord::RESET
        }
    );
    crate::game::combat::ability::cast_impact(&mut Functions::new(&mut w), c);
    let (_, q) = w.next_due_to().unwrap();
    assert_eq!(q.event.ints, [10500, 3]);
}

fn can_die_permanently(w: &mut World, caller: u32, o: u32) -> Vec<Value> {
    call(w, caller, GET_CAN_DIE_PERMANENTLY, &[O(o)])
}

/// GetCanDiePermanently (0x006645A0) pops one object (0x006645B7) and leaves exactly one integer (0x00664620).
#[test]
fn get_can_die_permanently_pops_one_object_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// A creature outside the pool with NoPermDeath (+0xBD8) 0, or none given, answers 1.
#[test]
fn get_can_die_permanently_a_creature_outside_the_pool_without_no_perm_death_can() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
    w.get_mut(c).unwrap().state.insert("no_perm_death", 0);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// NoPermDeath set answers 0 whether in the pool or not (JNZ at 0x006645EE, the pool not asked); any nonzero value.
#[test]
fn get_can_die_permanently_no_perm_death_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    for flag in [1, 2, -1] {
        w.get_mut(c).unwrap().state.insert("no_perm_death", flag);
        assert_eq!(can_die_permanently(&mut w, c, c), [I(0)], "flag {flag}");
    }
    w.get_mut(c)
        .unwrap()
        .state
        .insert("follower_state", crate::game::party::membership::AVAILABLE);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(0)]);
}

/// A pool member answers 0 though its NoPermDeath is 0 (`CCParty::IsInPartyPool` 0x006316F0 nonzero).
#[test]
fn get_can_die_permanently_a_pool_member_cannot() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("no_perm_death", 0);
    w.get_mut(c)
        .unwrap()
        .state
        .insert("follower_state", crate::game::party::membership::ACTIVE);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(0)]);
}

/// The hero is in the pool (+0x244, `party::in_pool`) with no follower state given: it answers 0.
#[test]
fn get_can_die_permanently_the_hero_cannot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let hero = w.hero();
    assert_eq!(w.get(hero).unwrap().kind, ObjectType::Creature);
    assert!(!w.get(hero).unwrap().state.contains_key("no_perm_death"));
    assert_eq!(can_die_permanently(&mut w, c, hero), [I(0)]);
}

/// Every pool state answers 0; a follower taken out of the pool (state 0) answers 1 again.
#[test]
fn get_can_die_permanently_every_pool_state_cannot_and_out_of_it_can() {
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::LOCKED_ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    let mut w = World::default();
    let c = creature(&mut w);
    for state in [ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE] {
        w.get_mut(c).unwrap().state.insert("follower_state", state);
        assert_eq!(can_die_permanently(&mut w, c, c), [I(0)], "state {state}");
    }
    w.get_mut(c).unwrap().state.insert("follower_state", 0);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// Anything GetCreatureById (0x005D58C0) does not find answers 0 (JZ at 0x006645DC): a placeable, an id of nothing,
/// OBJECT_INVALID; a placeable's NoPermDeath 0 alike.
#[test]
fn get_can_die_permanently_anything_not_a_creature_cannot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("no_perm_death", 0);
    for o in [p, 9999, OBJECT_INVALID] {
        assert_eq!(can_die_permanently(&mut w, c, o), [I(0)], "object {o}");
    }
}

/// The handler tests only NoPermDeath (+0xBD8, 0x006645E0) and the pool (0x0066460B), no health: a dead creature
/// outside the pool with NoPermDeath 0 answers 1, as it does alive.
#[test]
fn get_can_die_permanently_does_not_ask_whether_the_creature_is_dead() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    assert!(w.creature_dead(c));
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
    w.set_dead_for_test(c, false);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// The call changes nothing: the follower state, the flag and the pool are as they were.
#[test]
fn get_can_die_permanently_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = creature(&mut w);
    w.get_mut(a)
        .unwrap()
        .state
        .insert("follower_state", crate::game::party::membership::AVAILABLE);
    w.get_mut(c).unwrap().state.insert("no_perm_death", 1);
    let states = |w: &World| [c, a].map(|o| w.get(o).unwrap().state.clone());
    let before = (states(&w), crate::game::party::membership::pool(&w));
    for o in [c, a, w.hero()] {
        can_die_permanently(&mut w, c, o);
    }
    assert_eq!((states(&w), crate::game::party::membership::pool(&w)), before);
}

/// A save's tactics put back: refused for a creature with no tactics object (outside the pool), else the scripts read
/// them as saved (rows from 1, the objects and the item, the party AI switch, the preset id).
#[test]
fn saved_tactics_are_restored_and_read_by_the_scripts() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!restore_tactics(&mut w, c, TacticsData::default()));
    assert_eq!(tactics_of(&w, c), None);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    let t = |command| Tactic {
        enabled: true,
        target_type: 2,
        condition: 3,
        command,
        param: 5,
        target_object: Some(40),
        condition_object: None,
        command_item: OBJECT_INVALID,
        item_tag: "potion".into(),
        item_resref: "gen_im_potion".into(),
    };
    let data = TacticsData {
        enabled: true,
        dirty: false,
        preset_type: 2,
        preset_index: 1,
        entries: vec![t(7), t(8)],
        presets: vec![3, 9],
        custom: vec![vec![t(1)], Vec::new(), Vec::new()],
    };
    assert!(restore_tactics(&mut w, c, data.clone()));
    assert_eq!(tactics_of(&w, c), Some(data.clone()));
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(2)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_PRESET_ID, &[O(c)]),
        [I(9)],
        "PresetIdList[PresetIndex]"
    );
    assert_eq!(call(&mut w, c, GET_TACTIC_COMMAND, &[O(c), I(2)]), [I(8)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_TARGET_OBJECT, &[O(c), I(1)]), [O(40)]);
    assert_eq!(call(&mut w, c, GET_TACTIC_CONDITION_OBJECT, &[O(c), I(1)]), [O(0)]);
    assert_eq!(
        call(&mut w, c, GET_TACTIC_COMMAND_ITEM_TAG, &[O(c), I(1)]),
        [Value::String("potion".into())]
    );
    // A dirty preset answers 0; Enabled off is the party AI off, and GetNumTactics 0 with it.
    let dirty = TacticsData {
        dirty: true,
        enabled: false,
        ..data
    };
    assert!(restore_tactics(&mut w, c, dirty));
    assert_eq!(call(&mut w, c, GET_TACTIC_PRESET_ID, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_NUM_TACTICS, &[O(c)]), [I(0)]);
    assert!(w.get(c).unwrap().creature.party_ai_off);
}

/// GetConditionedAbilities' ints for `o` with the conditions `asked`, abi_base's rows as `AbilityRows` gives them.
fn conditioned_abilities(w: &mut World, o: u32, asked: i32) -> Vec<Value> {
    match &call_abi(w, GET_CONDITIONED_ABILITIES, &[O(o), I(asked)])[..] {
        [Value::Array(INTS, v)] => v.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// GetConditionedAbilities (0x006743A0) pops the object (0x006743CF), then the conditions (0x006743FB), and pushes one
/// int array (0x0067447E) over the cell beneath. The conditions are the second argument: 115 (a ranged weapon's 0x4)
/// fails with 0xC7 asked and no bow, and is not tested with 0x1.
#[test]
fn get_conditioned_abilities_0x006743a0_pops_object_then_conditions_and_pushes_one_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().creature.modal.push(115);
    for (asked, found) in [(0xC7, vec![I(115)]), (0x1, vec![])] {
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(I(asked)),
            Op::Const(O(c)),
            Op::Action {
                command: GET_CONDITIONED_ABILITIES,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = Functions::new(&mut w);
        f.data = Some(&AbilityRows);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(machine.stack(), [I(7), Value::array(INTS, found)], "asked {asked:#x}");
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers the empty array (the `JZ` at 0x0067442B): a
/// placeable whose data lists a failing mode, no object, an id the world does not have.
#[test]
fn get_conditioned_abilities_0x006743a0_is_empty_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().creature.modal.push(115);
    for o in [p, OBJECT_INVALID, 0x7777] {
        assert_eq!(conditioned_abilities(&mut w, o, -1), [], "object {o}");
    }
}

/// A creature's answer is `ForScript_GetConditionedAbilities` (0x0071DD10) on its stats: the modes switched on (+0xF8)
/// whose conditions fail (0x0071C310 not 1, 0x0071DD69), in the order switched on (0x0071DD20); one whose conditions hold
/// (200, no row) is left out.
#[test]
fn get_conditioned_abilities_0x006743a0_answers_the_failing_modes_in_order() {
    let mut w = World::default();
    let c = creature(&mut w);
    // 102 needs mode 200 on, 115 a ranged weapon: neither met while 200 is off and no bow is held.
    w.get_mut(c).unwrap().creature.modal.extend([102, 115]);
    assert_eq!(conditioned_abilities(&mut w, c, -1), [I(102), I(115)]);
    w.get_mut(c).unwrap().creature.modal.clear();
    w.get_mut(c).unwrap().creature.modal.extend([115, 102]);
    assert_eq!(conditioned_abilities(&mut w, c, -1), [I(115), I(102)]);
    // Mode 200 switched on: 102's condition holds and it drops out; 200 itself fails nothing.
    w.get_mut(c).unwrap().creature.modal.push(200);
    assert_eq!(conditioned_abilities(&mut w, c, -1), [I(115)]);
}

/// No mode switched on answers the empty array (the loop's tests at 0x0071DD28 and 0x0071DD3B), whatever the mask.
#[test]
fn get_conditioned_abilities_0x0071dd10_no_mode_answers_an_empty_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(w.get(c).unwrap().creature.modal.is_empty(), "fixture");
    for asked in [-1, 0xC7, 0] {
        assert_eq!(conditioned_abilities(&mut w, c, asked), [], "asked {asked:#x}");
    }
}

/// The mask is handed through as the conditions asked (PUSH EBX at 0x0071DD60): with none asked every mode passes
/// (0x0071C310 answers 1), so modes whose conditions fail under -1 are all left out.
#[test]
fn get_conditioned_abilities_0x0071dd10_an_empty_mask_fails_no_mode() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().creature.modal.extend([102, 115]);
    assert_eq!(conditioned_abilities(&mut w, c, -1), [I(102), I(115)], "fixture");
    assert_eq!(conditioned_abilities(&mut w, c, 0), []);
}

/// The stats are read straight from +0x7C4 (`Attribute::Get` 0x0053CC40 at 0x00674433), not through GetStats: a creature
/// without the party's data (stats+0x1B4) answers its failing modes as one with it does.
#[test]
fn get_conditioned_abilities_0x006743a0_needs_no_party_data() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().creature.modal.push(115);
    w.interface.quickbars.remove(&c);
    assert!(!crate::gui::quickbar::has_party_data(&w, c), "fixture");
    assert_eq!(conditioned_abilities(&mut w, c, 0xC7), [I(115)]);
    w.interface.quickbars.insert(c, Default::default());
    assert_eq!(conditioned_abilities(&mut w, c, 0xC7), [I(115)]);
}

/// An object of `kind` carrying area-of-effect data with `ability`, in the creature's area.
fn aoe_holder(w: &mut World, c: u32, kind: ObjectType, ability: i32) -> u32 {
    let area = w.get(c).unwrap().area;
    let id = w.add(kind, "a", "a", area, Vec3::ZERO);
    w.get_mut(id).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        ability,
        ..Default::default()
    });
    id
}

/// GetAbilitiesDueToAOEs' answer for `o`: the ints of the array it pushed.
fn abilities_due_to_aoes(w: &mut World, o: u32) -> Vec<Value> {
    match &call(w, o, GET_ABILITIES_DUE_TO_AOES, &[O(o)])[..] {
        [Value::Array(INTS, v)] => v.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// GetAbilitiesDueToAOEs (389, 0x006734B0): the areas of effect among the creature's regions (+0xBA8), walked in list
/// order (0x00673540-0x00673599), each one's ability (+0x4D4) pushed in that order (0x00673588), not sorted.
#[test]
fn get_abilities_due_to_aoes_0x006734b0_pushes_in_region_order() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 30);
    let b = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    let d = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 22);
    w.get_mut(c).unwrap().creature.regions = vec![a, b, d];
    assert_eq!(abilities_due_to_aoes(&mut w, c), [I(30), I(11), I(22)]);
    w.get_mut(c).unwrap().creature.regions = vec![d, a, b];
    assert_eq!(abilities_due_to_aoes(&mut w, c), [I(22), I(30), I(11)]);
}

/// GetAbilitiesDueToAOEs (0x006734B0) pops one object (0x006734E0) and pushes one int array (0x006735D0) over the cell
/// beneath, a creature's call and no object's alike.
#[test]
fn get_abilities_due_to_aoes_0x006734b0_pops_one_object_and_pushes_one_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    w.get_mut(c).unwrap().creature.regions = vec![a];
    for (o, found) in [(c, vec![I(11)]), (OBJECT_INVALID, vec![])] {
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(O(o)),
            Op::Action {
                command: GET_ABILITIES_DUE_TO_AOES,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(7), Value::array(INTS, found)]);
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers the empty array (the `JZ` at 0x00673529): a
/// placeable or a trigger whose data lists an area of effect, no object, an id the world does not have.
#[test]
fn get_abilities_due_to_aoes_0x006734b0_is_empty_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    for o in [p, t] {
        w.get_mut(o).unwrap().creature.regions = vec![a];
    }
    for o in [p, t, OBJECT_INVALID, 0x7777] {
        assert_eq!(abilities_due_to_aoes(&mut w, o), Vec::<Value>::new(), "object {o}");
    }
}

/// An id `GetAreaOfEffectObjectById` (0x005D5B90, its type byte compared at 0x005D5BBF) finds no area of effect for is
/// skipped (the `JZ` at 0x0067356F): a trigger, a placeable carrying area-of-effect data, an id the world no longer has.
#[test]
fn get_abilities_due_to_aoes_0x006734b0_skips_ids_that_name_no_area_of_effect() {
    let mut w = World::default();
    let c = creature(&mut w);
    let first = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    let placeable = aoe_holder(&mut w, c, ObjectType::Placeable, 33);
    let last = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 22);
    let area = w.get(c).unwrap().area;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.get_mut(c).unwrap().creature.regions = vec![first, trigger, placeable, 0x7777, last];
    assert_eq!(abilities_due_to_aoes(&mut w, c), [I(11), I(22)]);
}

/// An area of effect whose ability is 0 is skipped (the `JZ` at 0x0067357D); two with the same ability each push it (no
/// test of what is already there before the push_back at 0x00673588).
#[test]
fn get_abilities_due_to_aoes_0x006734b0_skips_ability_0_and_keeps_repeats() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    let none = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 0);
    let b = aoe_holder(&mut w, c, ObjectType::AreaOfEffect, 11);
    w.get_mut(c).unwrap().creature.regions = vec![a, none, b];
    assert_eq!(abilities_due_to_aoes(&mut w, c), [I(11), I(11)]);
}

/// IsConjuring (731, 0x00659CC0): a creature whose command is in its conjure sub-action (type 7, the compare at
/// 0x00659CFA), as the host files it, answers TRUE.
#[test]
fn is_conjuring_a_creature_in_its_conjure_answers_true() {
    let mut w = World::default();
    let c = creature(&mut w);
    set_conjuring(&mut w, c, Some(9));
    assert_eq!(call(&mut w, c, IS_CONJURING, &[O(c)]), [I(1)]);
}

/// A creature with no command (0x0073C7C7 answers 0), or one before or past its conjure, answers FALSE.
#[test]
fn is_conjuring_a_creature_not_in_its_conjure_answers_false() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_CONJURING, &[O(c)]), [I(0)]);
    set_conjuring(&mut w, c, Some(9));
    set_conjuring(&mut w, c, None);
    assert_eq!(call(&mut w, c, IS_CONJURING, &[O(c)]), [I(0)]);
}

/// Anything not a creature (`GetCreatureById` 0x005D58C0 null, the jump at 0x00659CF1) answers FALSE without being asked
/// for a sub-action, whatever it holds; no object at all too.
#[test]
fn is_conjuring_anything_not_a_creature_answers_false() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert(CONJURING, 9);
    assert_eq!(call(&mut w, c, IS_CONJURING, &[O(p)]), [I(0)]);
    assert_eq!(call(&mut w, c, IS_CONJURING, &[O(OBJECT_INVALID)]), [I(0)]);
}

/// The handler pops its one object and pushes one integer: the stack holds that answer alone, whichever it is.
#[test]
fn is_conjuring_pops_one_object_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    for conjuring in [None, Some(9)] {
        set_conjuring(&mut w, c, conjuring);
        for o in [c, OBJECT_INVALID] {
            let stack = call(&mut w, c, IS_CONJURING, &[O(o)]);
            assert!(matches!(stack[..], [I(_)]), "{conjuring:?} {o}: {stack:?}");
        }
    }
}

/// SetCombatState (0x006AE0A0): a value held is a no-op; only 1 enters, any other value runs the leave (the attack target
/// back to none); the value is stored raw.
#[test]
fn the_combat_state_is_stored_raw_and_only_one_enters() {
    let mut w = World::default();
    let c = creature(&mut w);
    let state = |w: &World| w.get(c).unwrap().state.get("combat_state").copied().unwrap_or(0);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    w.get_mut(c).unwrap().creature.attack_target = Some(7);
    // Held: nothing happens, the target stays.
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!((state(&w), w.get(c).unwrap().creature.attack_target), (1, Some(7)));
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(2)]);
    assert_eq!((state(&w), w.get(c).unwrap().creature.attack_target), (2, None));
    assert_eq!(call(&mut w, c, GET_COMBAT_STATE, &[O(c)]), [I(2)]);
}

/// `SetCombatState` (0x006AE0A0) runs `EnterCombat` for a 1 and `LeaveCombat` for any other value at every change of the stored
/// value (0x006AE0B7), a change between two values neither of them 1 included, and both of a 1 and a 0 set in one step, in
/// order; a value held runs neither.
#[test]
fn set_combat_state_0x006ae0a0_runs_the_enter_or_leave_at_every_change() {
    /// Fixture: a combat state other than 0 and 1.
    const OTHER: i32 = 2;
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(OTHER)]);
    /// Fixture: the enter's value.
    const ENTER: i32 = 1;
    /// Fixture: the leave's value set after it.
    const LEAVE: i32 = 0;
    assert_eq!(
        w.combat_changes.iter().map(|&(c, v, _)| (c, v)).collect::<Vec<_>>(),
        [(c, ENTER), (c, LEAVE), (c, OTHER)]
    );
}

/// `EnterCombat` (0x006ABA40) runs inside `SetCombatState` (0x006AE0A0, the CALL at 0x006AE0B9): a humanoid with its weapons
/// not drawn and no command (`GetCurrentCommandType` 0 at 0x006ABA8F) has its draw queued at the back before the call
/// returns, a Sheathing whose int 0 draws (`SetInteger(0, 1)` at 0x006ABAF1) and whose end sends no COMMAND_COMPLETE
/// (`QueueNewCommand`'s last argument 0 at 0x006ABB0F) (#521).
#[test]
fn set_combat_state_0x006ae0a0_queues_a_humanoids_draw_inside_the_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    let o = w.get(c).unwrap();
    let queued: Vec<(i32, i32, bool)> = o.commands.iter().map(|q| (q.kind, q.ints[0], q.silent)).collect();
    assert_eq!(queued, [(crate::game::commands::SHEATHING, 1, true)]);
    assert!(o.current.is_none());
}

/// The draw `SetCombatState` queues is the queue's when the script goes on: `rules_core`'s reply to a first hostile
/// (`SetCombatState(OBJECT_SELF, TRUE)`, then `WR_ClearAllCommands(OBJECT_SELF, TRUE)`) frees it (`ForScript_ClearAllCommands`
/// 0x0073C930 frees every queued command not static, 0x0073C985), so the AI's command is alone in the queue and its end asks
/// the AI again (#521: queued after the AI's attack instead, the silent draw ended the creature's combat rounds).
#[test]
fn set_combat_state_0x006ae0a0_the_scripts_hard_clear_after_it_frees_the_draw() {
    use crate::scripting::commands::names::{CLEAR_ALL_COMMANDS, COMMAND_WAIT};
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]);
    assert!(w.get(c).unwrap().commands.is_empty());
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::ADD_COMMAND,
        &[O(c), wait, I(0), I(0)],
    );
    let kinds: Vec<i32> = w.get(c).unwrap().commands.iter().map(|q| q.kind).collect();
    assert_eq!(kinds, [crate::game::commands::WAIT]);
}

/// `EnterCombat` (0x006ABA40) asks for the command under way (`GetCurrentCommandType` 0x0073C600 at 0x006ABA8F, which reads
/// the `CurrentActionQueue`'s first word and not the waiting list): a script that queues a command and sets the combat state
/// before the creature's next step finds none under way, so the draw is queued behind that command.
#[test]
fn set_combat_state_0x006ae0a0_queues_the_draw_behind_a_command_queued_and_not_begun() {
    use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_WAIT};
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0)]);
    assert!(w.get(c).unwrap().current.is_none());
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    let kinds: Vec<i32> = w.get(c).unwrap().commands.iter().map(|q| q.kind).collect();
    assert_eq!(kinds, [crate::game::commands::WAIT, crate::game::commands::SHEATHING]);
}

/// `EnterCombat` (0x006ABA40) queues nothing for a humanoid with a command under way (`GetCurrentCommandType` not 0,
/// 0x006ABA8F) or with its weapons drawn (0x006ABA80).
#[test]
fn set_combat_state_0x006ae0a0_queues_no_draw_with_a_command_under_way_or_drawn_weapons() {
    use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_WAIT};
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0)]);
    assert!(w.start_next(c).is_some(), "the creature's step starts the wait");
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert!(w.get(c).unwrap().commands.is_empty());
    assert_eq!(
        w.get(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(crate::game::commands::WAIT)
    );
    let d = creature(&mut w);
    w.get_mut(d).unwrap().state.insert("humanoid", 1);
    crate::world::creature::drawn_weapons::set_weapons_drawn(
        w.get_mut(d).unwrap(),
        true,
        crate::world::creature::drawn_weapons::DrawnHand::Both,
    );
    call(&mut w, d, SET_COMBAT_STATE, &[O(d), I(1)]);
    assert!(w.get(d).unwrap().commands.is_empty());
}

/// `EnterCombat` (0x006ABA40) for a non-humanoid with no command (0x006ABB73): row 100 `enter` put in front, static
/// (`QueueNewCommand(0xE, data, 1, 1, 0, -1, 1)` at 0x006ABBC9), inside `SetCombatState`.
#[test]
fn set_combat_state_0x006ae0a0_puts_a_non_humanoids_enter_in_front_inside_the_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    let queued: Vec<(i32, i32, bool)> = w
        .get(c)
        .unwrap()
        .commands
        .iter()
        .map(|q| (q.kind, q.ints[0], q.is_static))
        .collect();
    assert_eq!(
        queued,
        [(
            crate::game::commands::PLAY_ANIMATION,
            crate::game::carry_out::ENTER,
            true
        )]
    );
}

/// The party's alerts for tactics slots and abilities come from the script commands that give them, as the exe's callers of
/// the alert functions do: `SetNumTactics` (0x0066D6B9) tells of the slots gained when asked to; `AddAbility` (0x00669AB0)
/// raises the ability banner only for an ability given with its third argument set to a creature in the pool, and refuses
/// an item's ability (type 4) and an ability with no row.
#[test]
fn tactics_slots_and_abilities_tell_the_party_when_asked() {
    use crate::gui::AlertRequest::{TacticsSlots, UberAbility};
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().state.insert("follower_state", 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(2), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(5), I(0)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(8), I(1)]);
    assert_eq!(
        crate::gui::interface_queues::take_alert_requests(&mut w),
        [
            TacticsSlots { creature: c, gained: 2 },
            TacticsSlots { creature: c, gained: 5 }
        ],
        "only a rise, only when asked: not the same count, not a shrink"
    );
    let hero = w.hero();
    call_abi(&mut w, ADD_ABILITY, &[O(hero), I(100), I(0)]);
    assert!(
        crate::gui::interface_queues::take_alert_requests(&mut w).is_empty(),
        "no banner without the flag"
    );
    call_abi(&mut w, ADD_ABILITY, &[O(hero), I(101), I(1)]);
    call_abi(&mut w, ADD_ABILITY, &[O(hero), I(102), I(1)]);
    call_abi(&mut w, ADD_ABILITY, &[O(hero), I(103), I(1)]);
    let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
    call_abi(&mut w, ADD_ABILITY, &[O(stranger), I(110), I(1)]);
    let banners = crate::gui::interface_queues::take_alert_requests(&mut w);
    assert!(
        matches!(banners[..], [UberAbility { creature, ability: 101, kind: 2, name: 777, .. }] if creature == hero),
        "{banners:?}"
    );
    assert_eq!(
        call_abi(&mut w, HAS_ABILITY, &[O(hero), I(102)]),
        [I(0)],
        "an item's ability is refused"
    );
    assert_eq!(
        call_abi(&mut w, HAS_ABILITY, &[O(hero), I(103)]),
        [I(0)],
        "no row, no ability"
    );
    assert_eq!(
        call_abi(&mut w, HAS_ABILITY, &[O(stranger), I(110)]),
        [I(1)],
        "given outside the pool, with no banner"
    );
}

/// A creature of group 5, as `IsCreatureHostileToGroup`'s tests use it.
fn creature_of_group_5(w: &mut World) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("group", 5);
    c
}

/// `AIMaster::IsCreatureHostileToGroup` (0x0064B9E0): a creature that is not there (a null pointer, 0x0064B9E5) is hostile
/// to no group, whatever the matrix holds.
#[test]
fn a_missing_creature_is_hostile_to_no_group() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_hostile(0, 1, true);
    assert!(!crate::game::combat::hostile_to_group(&w, 1, c + 1000));
    assert!(!crate::game::combat::hostile_to_group(&w, 0, c + 1000));
}

/// 0x0064B9FE: a creature is never hostile to its own group (+0x3C0), and that return comes before the override test at
/// 0x0064BA2B, so not even an override of 1 makes it so.
#[test]
fn a_creature_is_never_hostile_to_its_own_group_even_overridden() {
    let mut w = World::default();
    let c = creature_of_group_5(&mut w);
    assert!(!crate::game::combat::hostile_to_group(&w, 5, c));
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
    assert!(
        !crate::game::combat::hostile_to_group(&w, 5, c),
        "the own-group return precedes the override"
    );
    assert!(
        crate::game::combat::hostile_to_group(&w, 6, c),
        "the override answers any other group"
    );
}

/// Without an override the matrix answers for the pair whichever side is higher: the row of the higher group
/// (FindHostilityRow, 0x0064BA12) asked about the lower (IsHostileTo, 0x0064BA24).
#[test]
fn a_creature_takes_the_matrix_for_a_group_above_or_below_its_own() {
    let mut w = World::default();
    let c = creature_of_group_5(&mut w);
    w.set_hostile(3, 5, true);
    w.set_hostile(5, 9, true);
    assert!(
        crate::game::combat::hostile_to_group(&w, 3, c),
        "a lower group: row 5 lists 3"
    );
    assert!(
        crate::game::combat::hostile_to_group(&w, 9, c),
        "a higher group: row 9 lists 5"
    );
    w.set_hostile(9, 5, false);
    assert!(!crate::game::combat::hostile_to_group(&w, 9, c));
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
}

/// With no row for the higher group (FindHostilityRow null, 0x0064BA19) the answer stays the starting 0 (0x0064B9FC): a pair
/// the matrix does not hold is not hostile. A row lists only lower groups, so after a load row 5 listing 7 is never asked
/// about the pair (5, 7); row 7 listing 5 is.
#[test]
fn a_pair_the_matrix_lacks_is_not_hostile() {
    let mut w = World::default();
    let c = creature_of_group_5(&mut w);
    assert!(!crate::game::combat::hostile_to_group(&w, 7, c));
    assert!(!crate::game::combat::hostile_to_group(&w, 2, c));
    w.restore_hostility(&[(5, vec![7]), (7, vec![2])]);
    assert!(!crate::game::combat::hostile_to_group(&w, 7, c));
    w.restore_hostility(&[(7, vec![5])]);
    assert!(crate::game::combat::hostile_to_group(&w, 7, c));
}

/// A reaction override (+0x3B8 set, 0x0064BA2B) replaces the matrix's answer with its value (+0x3BC, 0x0064BA34) both ways:
/// 0 against a hostile pair, 1 against a peaceful one, and the matrix again once ResetReaction takes it off.
#[test]
fn a_reaction_override_replaces_the_matrix_either_way() {
    let mut w = World::default();
    let c = creature_of_group_5(&mut w);
    w.set_hostile(3, 5, true);
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(0)]);
    assert!(
        !crate::game::combat::hostile_to_group(&w, 3, c),
        "0 beats a hostile matrix"
    );
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
    assert!(
        crate::game::combat::hostile_to_group(&w, 4, c),
        "1 beats a peaceful matrix"
    );
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
    call(&mut w, c, crate::scripting::commands::names::RESET_REACTION, &[O(c)]);
    assert!(!crate::game::combat::hostile_to_group(&w, 4, c), "the matrix again");
    assert!(crate::game::combat::hostile_to_group(&w, 3, c));
}

/// The override's whole dword is returned (0x0064BA34) and the one caller (0x006B8470) tests it `== 1`: any other value is
/// not hostile, even to a group the matrix holds hostile.
#[test]
fn only_an_override_of_one_is_hostile() {
    let mut w = World::default();
    let c = creature_of_group_5(&mut w);
    w.set_hostile(3, 5, true);
    for v in [2, -1, 256] {
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(v)]);
        assert!(!crate::game::combat::hostile_to_group(&w, 3, c), "override {v}");
        assert!(!crate::game::combat::hostile_to_group(&w, 4, c), "override {v}");
    }
}

/// A creature of `group`, for IsCreatureHostile's (0x0064B900) tests.
fn creature_in_group(w: &mut World, group: i32) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().state.insert("group", group);
    c
}

/// 0x0064B90C, 0x0064B914: a side that is no creature (its pointer null) is never hostile, the groups' hostility aside.
#[test]
fn is_creature_hostile_needs_two_creatures() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 0);
    let b = creature_in_group(&mut w, 1);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    let area = w.get(a).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("group", 1);
    assert!(!crate::game::combat::hostile_to(&w, a, p));
    assert!(!crate::game::combat::hostile_to(&w, p, a));
    assert!(!crate::game::combat::hostile_to(&w, a, b + 1000));
    assert!(!crate::game::combat::hostile_to(&w, b + 1000, a));
}

/// 0x0064B938-0x0064B952: of different groups, an override of 1 on either side makes friendly groups hostile, both ways.
#[test]
fn is_creature_hostile_an_override_of_one_across_groups_is_hostile() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 4);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(b), I(1)]);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    assert!(crate::game::combat::hostile_to(&w, b, a));
    // Both overridden, one 0 and one 1: still hostile, either one's 1 is enough.
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(0)]);
    assert!(crate::game::combat::hostile_to(&w, a, b));
}

/// 0x0064B95C: of different groups, an override of 0 and none on the other side is not hostile, hostile groups or not; once
/// ResetReaction takes it off, the matrix answers again.
#[test]
fn is_creature_hostile_an_override_of_zero_beats_hostile_groups() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 4);
    w.set_hostile(3, 4, true);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(0)]);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    assert!(!crate::game::combat::hostile_to(&w, b, a));
    call(&mut w, a, crate::scripting::commands::names::RESET_REACTION, &[O(a)]);
    assert!(crate::game::combat::hostile_to(&w, a, b));
}

/// 0x0064B948: within one group the override is not asked (the jump to the matrix, 0x0064B966), and the matrix never
/// holds a group hostile to itself.
#[test]
fn is_creature_hostile_never_within_one_group_even_overridden() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 3);
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(1)]);
    call(&mut w, a, SET_REACTION_OVERRIDE, &[O(b), I(1)]);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    w.set_hostile(3, 3, true);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
}

/// 0x0064B966-0x0064B97E: with no override the groups' hostility answers, the same whichever creature is given first, as
/// SetGroupHostility sets it either way round.
#[test]
fn is_creature_hostile_without_override_takes_the_groups_hostility_either_order() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 9);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    w.set_hostile(9, 3, true);
    assert!(crate::game::combat::hostile_to(&w, a, b));
    assert!(crate::game::combat::hostile_to(&w, b, a));
    w.set_hostile(3, 9, false);
    assert!(!crate::game::combat::hostile_to(&w, a, b));
    assert!(!crate::game::combat::hostile_to(&w, b, a));
}

/// 0x0064B94C, 0x0064B954: only an override value of exactly 1 is hostile; any other is not, even between friendly groups
/// and with the matrix holding them hostile.
#[test]
fn is_creature_hostile_only_an_override_of_one_counts() {
    let mut w = World::default();
    let a = creature_in_group(&mut w, 3);
    let b = creature_in_group(&mut w, 4);
    w.set_hostile(3, 4, true);
    for v in [2, -1, 256] {
        call(&mut w, a, SET_REACTION_OVERRIDE, &[O(a), I(v)]);
        assert!(!crate::game::combat::hostile_to(&w, a, b), "override {v}");
    }
}

/// abi_base as [`AbilityRows`] has it, and a row 0 too: a talent with no prerequisite, so that an ability left at 0 is open.
struct RowZero;

impl crate::world::game::Data for RowZero {
    fn m2da_int(&self, table: i32, column: &str, row: i32, s: &str) -> Option<i32> {
        if (table, row) == (1, 0) {
            return Some(i32::from(column == "AbilityType"));
        }
        AbilityRows.m2da_int(table, column, row, s)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, s: &str) -> Option<String> {
        AbilityRows.m2da_string(table, column, row, s)
    }
}

/// `HasAbilityPreRequisites` (0x00715E10) asked with the tables given.
fn pre_requisites(w: &mut World, d: &dyn crate::world::game::Data, args: &str) -> Option<bool> {
    let mut f = Functions::new(w);
    f.data = Some(d);
    f.has_ability_pre_requisites(args)
}

/// A creature at level 3 with STR 12 (ability 100's prerequisites), with no party data.
fn level_three(w: &mut World) -> u32 {
    let c = creature(w);
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(15), F(3.0), I(BASE)]);
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(1), F(12.0), I(BASE)]);
    c
}

/// 0x00715F02..0x00715F1A: a creature that meets the ability's prerequisites answers true, IsAbilityAvailable's answer.
#[test]
fn has_ability_pre_requisites_0x00715e10_answers_is_ability_available() {
    let mut w = World::default();
    let c = level_three(&mut w);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 100")), Some(true));
}

/// 0x00715F07: prerequisites not met answer false, not nothing: the level and STR 100 needs, the ability 101 needs.
#[test]
fn has_ability_pre_requisites_0x00715e10_answers_false_when_a_prerequisite_is_not_met() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 100")), Some(false));
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 101")), Some(false));
    w.get_mut(c).unwrap().abilities.add_ability(100);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 101")), Some(true));
}

/// 0x00715EE6: an id that is no creature (no object at all, or an object of another type, 0x005D58EC) has no answer.
#[test]
fn has_ability_pre_requisites_0x00715e10_without_a_creature_answers_nothing() {
    let mut w = World::default();
    let c = level_three(&mut w);
    let area = w.get(c).unwrap().area;
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, "999999 100"), None);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{placeable} 100")), None);
}

/// 0x00715EDF: any creature of the world is asked, and its stats directly: one without the party's per-member data, for
/// whom the script's IsAbilityAvailable answers 0 (its getter 0x0069FE20), has the interface's answer.
#[test]
fn has_ability_pre_requisites_0x00715e10_answers_a_creature_outside_the_party() {
    let mut w = World::default();
    let c = level_three(&mut w);
    assert!(!w.interface.quickbars.contains_key(&c));
    assert_eq!(call_abi(&mut w, IS_ABILITY_AVAILABLE, &[O(c), I(100)]), [I(0)]);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 100")), Some(true));
}

/// 0x00715EBD, 0x00715ECF: the creature is read first, the ability second, whitespace skipped, each up to its first
/// non-digit: "<creature>x100" is the creature, and the ability after it has no number.
#[test]
fn has_ability_pre_requisites_0x00715e10_reads_the_creature_then_the_ability() {
    let mut w = World::default();
    let c = level_three(&mut w);
    assert_eq!(
        pre_requisites(&mut w, &AbilityRows, &format!(" \t{c}  \t100 ")),
        Some(true)
    );
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c} 100xyz")), Some(true));
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("100 {c}")), None);
    assert_eq!(pre_requisites(&mut w, &RowZero, &format!("{c}x100")), Some(true));
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c}x100")), Some(false));
}

/// 0x00715EB1: a first argument with no number leaves the creature 0xFFFFFFFF, no creature: no answer, and a later number
/// is not taken for it.
#[test]
fn has_ability_pre_requisites_0x00715e10_unread_creature_answers_nothing() {
    let mut w = World::default();
    let c = level_three(&mut w);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("abc {c} 100")), None);
    assert_eq!(pre_requisites(&mut w, &AbilityRows, ""), None);
    assert_eq!(
        pre_requisites(&mut w, &AbilityRows, &format!("{OBJECT_INVALID} 100")),
        None
    );
}

/// 0x00715ECB: an ability missing or with no number stays 0: the creature is asked about ability 0, open where abi_base
/// has a row 0 and not where it has none.
#[test]
fn has_ability_pre_requisites_0x00715e10_unread_ability_asks_ability_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(pre_requisites(&mut w, &RowZero, &format!("{c}")), Some(true));
    assert_eq!(pre_requisites(&mut w, &RowZero, &format!("{c} abc")), Some(true));
    assert_eq!(pre_requisites(&mut w, &RowZero, &format!("{c} 100")), Some(false));
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &format!("{c}")), Some(false));
}

/// 0x00454190: the unsigned read takes a minus, wrapping: "-<n>" is the id 2^32 - n, and "-1" is 0xFFFFFFFF, no creature.
#[test]
fn has_ability_pre_requisites_0x00715e10_wraps_a_negative_creature() {
    let mut w = World::default();
    let c = level_three(&mut w);
    let negative = format!("-{} 100", c.wrapping_neg());
    assert_eq!(pre_requisites(&mut w, &AbilityRows, &negative), Some(true));
    assert_eq!(pre_requisites(&mut w, &AbilityRows, "-1 100"), None);
}

/// A use-ability command under way, as CommandUseAbility files it: int 0 the ability, object 0 the target, object 1 the
/// item, the location the point (the exe's vector 0).
fn set_ability_result_use(
    ability: i32,
    target: u32,
    item: Option<u32>,
    point: Vec3,
) -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ability],
        objects: std::iter::once(target).chain(item).collect(),
        location: Some(crate::game::commands::Location {
            area: OBJECT_INVALID,
            position: point,
            facing: 0.0,
            orientation: None,
        }),
        ..Default::default()
    }
}

/// `SetAbilityResult` (0x0065E050): a call of 2 arguments pops the object and the result alone (`CMP [EBP+0xc],2 / JLE` at
/// 0x0065E09D), so what lies under them stays on the stack, nothing is pushed, and the projectile target written is the
/// 0 stored at 0x0065E0A1.
#[test]
fn set_ability_result_0x0065e050_two_arguments_pop_no_projectile_target_and_write_0() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call_counted, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.get_mut(c).unwrap().current = Some(set_ability_result_use(10500, OBJECT_INVALID, None, Vec3::ZERO));
    w.get_mut(c).unwrap().creature.cast.projectile_target = 7;
    let left = call_counted(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(4), I(99)], 2);
    assert_eq!(left, [I(99)]);
    let record = w.get(c).unwrap().creature.cast;
    assert_eq!((record.resistance, record.projectile_target), (4, 0));
}

/// 0x0065E0B6: with 3 arguments the projectile target is popped after the result and goes to +0x40 (0x0065E165); the
/// result goes to +8 (0x0065E157). Nothing is pushed.
#[test]
fn set_ability_result_0x0065e050_three_arguments_write_result_and_projectile_target() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.get_mut(c).unwrap().current = Some(set_ability_result_use(10500, OBJECT_INVALID, None, Vec3::ZERO));
    assert!(call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(4), I(2)]).is_empty());
    let record = w.get(c).unwrap().creature.cast;
    assert_eq!((record.resistance, record.projectile_target), (4, 2));
}

/// 0x0065E0F0-0x0065E15E: the record takes the command under way's int 0 as its ability (+0), its object 0 as the target
/// (+4), its vector 0, the use's point, as +0x10, and its object 1 as the item (+0x3C).
#[test]
fn set_ability_result_0x0065e050_copies_the_commands_ability_target_point_and_item() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let t = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let point = Vec3::new(3.0, 4.0, 5.0);
    w.get_mut(c).unwrap().current = Some(set_ability_result_use(10500, t, Some(item), point));
    call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(1), I(0)]);
    let record = w.get(c).unwrap().creature.cast;
    assert_eq!(
        (record.ability, record.target, record.point, record.item),
        (10500, t, point, item)
    );
}

/// `CDataArrays::GetObject` (0x00A5A2B0) answers -1 for an index past the list: a command with no object 1 writes
/// OBJECT_INVALID as the item, over what the record held.
#[test]
fn set_ability_result_0x0065e050_no_object_1_writes_no_item() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.get_mut(c).unwrap().creature.cast.item = 1234;
    w.get_mut(c).unwrap().current = Some(set_ability_result_use(10500, c, None, Vec3::ZERO));
    call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(1), I(0)]);
    assert_eq!(w.get(c).unwrap().creature.cast.item, OBJECT_INVALID);
}

/// The counter (+0xC) is not among the fields written (0x0065E141-0x0065E165): the hits counted before stay.
#[test]
fn set_ability_result_0x0065e050_keeps_the_impact_counter() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.get_mut(c).unwrap().creature.cast.hits = 5;
    w.get_mut(c).unwrap().current = Some(set_ability_result_use(10500, c, None, Vec3::ZERO));
    call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(1), I(0)]);
    assert_eq!(w.get(c).unwrap().creature.cast.hits, 5);
}

/// `GetCreatureById` (0x005D58C0, `JNZ` at 0x0065E0D3): an object that is not a creature has nothing written, even with a
/// command under way, and the script goes on.
#[test]
fn set_ability_result_0x0065e050_not_a_creature_writes_nothing() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().current = Some(set_ability_result_use(10500, p, None, Vec3::new(1.0, 1.0, 1.0)));
    assert!(call(&mut w, hero, SET_ABILITY_RESULT, &[O(p), I(4), I(2)]).is_empty());
    assert_eq!(w.get(p).unwrap().creature.cast, CastRecord::RESET);
}

/// `GetCurrentCommand` (0x0073C5F0, `JZ` at 0x0065E0EE) reads the command under way, not the queue's front: a creature
/// with a use only queued has nothing written.
#[test]
fn set_ability_result_0x0065e050_a_queued_command_is_not_under_way() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.get_mut(c)
        .unwrap()
        .commands
        .push_back(set_ability_result_use(10500, c, None, Vec3::new(1.0, 1.0, 1.0)));
    assert!(call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(4), I(2)]).is_empty());
    assert_eq!(w.get(c).unwrap().creature.cast, CastRecord::RESET);
}

/// `PlayOverlayAnimation` (0x00659300, command 196): the object must be found (0x00659375) and the force int is passed on
/// (0x00696B50's `force`); nothing is asked for a missing object.
#[test]
fn play_overlay_animation_0x00659300_asks_the_host_with_the_force_flag() {
    use crate::scripting::commands::names::PLAY_ADDITIVE_ANIMATION;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(c), I(103), I(1)]);
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(0x7F00_0001), I(103), I(1)]);
    assert_eq!(w.additive_animations, [(c, 103, true)]);
}

/// `GetObjectById` (0x005D5BE0) finds any object, not a creature alone: a placeable is asked too.
#[test]
fn play_overlay_animation_0x00659300_asks_any_object_found() {
    use crate::scripting::commands::names::PLAY_ADDITIVE_ANIMATION;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(p), I(7), I(0)]);
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(OBJECT_INVALID), I(7), I(0)]);
    assert_eq!(w.additive_animations, [(p, 7, false)]);
}

/// The force int is a flag (`CMP [ESP+8],0 / SETNZ`, 0x0065938C-0x0065939C): 0 unforced, any other value forced.
#[test]
fn play_overlay_animation_0x00659300_force_is_any_nonzero_int() {
    use crate::scripting::commands::names::PLAY_ADDITIVE_ANIMATION;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    for force in [0, 1, 2, -1] {
        call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(c), I(103), I(force)]);
    }
    let forced: Vec<bool> = w.additive_animations.iter().map(|r| r.2).collect();
    assert_eq!(forced, [false, true, true, true]);
}

/// The object, the row, then the force int popped (0x00659315, 0x0065933C, 0x00659358); nothing pushed (0x006593AB).
#[test]
fn play_overlay_animation_0x00659300_pops_three_in_order_and_pushes_nothing() {
    use crate::scripting::commands::names::PLAY_ADDITIVE_ANIMATION;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    assert!(call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(c), I(55), I(0)]).is_empty());
    assert!(call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(0x7F00_0001), I(55), I(1)]).is_empty());
    assert_eq!(w.additive_animations, [(c, 55, false)]);
}

/// Fixture: abi_base (table 1) and guitypes (table 0x6F) for `CCCreatureStats::CountAbilities` (0x0071A2F0). 1 a talent, 2 a
/// spell, 4 an item ability, 5 of AbilityType 9 (kept in the talents' vector), all GUIType 5; 3 a skill of GUIType 6; 6 of
/// AbilityType 0 and 7 with no row (in no vector); 8 a talent of GUIType 7, which has no guitypes row (so no GUI record).
struct CountRows;

impl crate::world::game::Data for CountRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (0x6F, "CombatTraining", 5 | 6) => Some(0),
            (1, "AbilityType", 1 | 8) => Some(abilities::TALENT),
            (1, "AbilityType", 2) => Some(abilities::SPELL),
            (1, "AbilityType", 3) => Some(abilities::SKILL),
            (1, "AbilityType", 4) => Some(abilities::ITEM),
            (1, "AbilityType", 5) => Some(9),
            (1, "AbilityType", 6) => Some(0),
            (1, "GUIType", 1 | 2 | 4 | 5) => Some(5),
            (1, "GUIType", 3) => Some(6),
            (1, "GUIType", 6) => Some(5),
            (1, "GUIType", 8) => Some(7),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// GetAbilityCount (`CCCreatureStats::CountAbilities` 0x0071A2F0) of `o` with [`CountRows`] at hand.
fn count_abilities_of(w: &mut World, o: u32, kind: i32, gui: i32) -> Vec<Value> {
    let ops = vec![
        Op::Const(I(gui)),
        Op::Const(I(kind)),
        Op::Const(O(o)),
        Op::Action {
            command: GET_ABILITY_COUNT,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&CountRows);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// A creature holding the abilities given, in that order.
fn creature_holding(w: &mut World, held: &[i32]) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().abilities.extend(held);
    c
}

#[test]
fn count_abilities_of_type_0_counts_all_four_vectors() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[1, 2, 3, 4, 5, 6, 7, 8]);
    // Talents 1, 5, 8; spell 2; skill 3; item ability 4 (+0x150 to +0x180); 6 and 7 in none.
    assert_eq!(count_abilities_of(&mut w, c, 0, 0), [I(6)]);
}

#[test]
fn count_abilities_of_one_type_counts_its_vector_alone() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 0), [I(3)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::SPELL, 0), [I(1)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::SKILL, 0), [I(1)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::ITEM, 0), [I(1)]);
}

#[test]
fn count_abilities_of_a_type_outside_0_to_4_counts_the_talents() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[1, 2, 3, 4, 5, 8]);
    // 0x007199D0: a type outside 1 to 4 answers +0x150, the talents' vector.
    assert_eq!(count_abilities_of(&mut w, c, 5, 0), [I(3)]);
    assert_eq!(count_abilities_of(&mut w, c, 9, 0), [I(3)]);
    assert_eq!(count_abilities_of(&mut w, c, -1, 0), [I(3)]);
}

#[test]
fn count_abilities_counts_an_ability_type_above_4_as_a_talent() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[5]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 0), [I(1)]);
    assert_eq!(count_abilities_of(&mut w, c, 0, 0), [I(1)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::SPELL, 0), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::ITEM, 0), [I(0)]);
}

#[test]
fn count_abilities_counts_no_ability_without_a_type() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[6, 7]);
    assert_eq!(count_abilities_of(&mut w, c, 0, 0), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 0), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, c, 9, 0), [I(0)]);
}

#[test]
fn count_abilities_with_a_gui_type_counts_only_records_of_it() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[1, 2, 3, 4, 5, 6, 7, 8]);
    // GUIType 5: 1, 2, 4, 5 (6 has no vector though its row's GUIType is 5).
    assert_eq!(count_abilities_of(&mut w, c, 0, 5), [I(4)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 5), [I(2)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::SKILL, 5), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, c, abilities::SKILL, 6), [I(1)]);
    assert_eq!(count_abilities_of(&mut w, c, 0, 6), [I(1)]);
    assert_eq!(
        count_abilities_of(&mut w, c, 9, 5),
        [I(2)],
        "the talents' fallback, filtered too"
    );
}

#[test]
fn count_abilities_with_a_gui_type_skips_an_ability_with_no_gui_record() {
    let mut w = World::default();
    let c = creature_holding(&mut w, &[8]);
    // 8's GUIType 7 has no guitypes row: `GuiAbilityRecords::Find` (0x0062C730) finds no record (0x0071A379).
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 7), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, c, 0, 7), [I(0)]);
    // With GUIType 0 no record is asked: the vector's size.
    assert_eq!(count_abilities_of(&mut w, c, abilities::TALENT, 0), [I(1)]);
}

#[test]
fn count_abilities_of_anything_not_a_creature_is_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().abilities.extend([1]);
    assert_eq!(count_abilities_of(&mut w, p, 0, 0), [I(0)]);
    assert_eq!(count_abilities_of(&mut w, OBJECT_INVALID, 0, 0), [I(0)]);
}

/// A world whose properties.gda rows hold Mana/Stamina (8) as a depletable, Min 0 and Max 999, or none where `with_mana` is
/// false (another row stands in, so the table is read); and a creature in it with property 8's base 30.
fn mana_world(with_mana: bool) -> (World, u32) {
    use crate::world::properties::{Kind, Row, Rows};
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let mut rows = Rows::new();
    rows.insert(1, row(Kind::Attribute));
    if with_mana {
        rows.insert(MANA_STAMINA, row(Kind::Depletable));
    }
    let mut w = World::default();
    w.property_rows = Some(Arc::new(rows));
    let c = creature(&mut w);
    Functions::new(&mut w).set_property(c, MANA_STAMINA, crate::world::properties::BASE, 30.0);
    (w, c)
}

/// The MANA_STAM_DEPLETED events queued for `c` since the last call, by their creators (the queue is taken).
fn depleted_creators(w: &mut World, c: u32) -> Vec<u32> {
    w.take_due_for_test()
        .into_iter()
        .filter(|(to, e)| *to == c && e.kind == MANA_STAM_DEPLETED)
        .map(|(_, e)| e.creator)
        .collect()
}

/// Sets property 8's current through `SetCreatureProperty`'s path (`CCCreatureStats::SetCurrent` 0x0071B320, which notifies
/// with the current from before).
fn set_mana(w: &mut World, c: u32, current: f32) {
    Functions::new(w).set_property(c, MANA_STAMINA, crate::world::properties::CURRENT, current);
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): a current above 0 before the write and at or below 0 after it queues
/// EVENT_TYPE_MANA_STAM_DEPLETED (0x40) once, no delay, the creature its creator (0x006AFC96).
#[test]
fn on_mana_stamina_changed_0x006afb90_raises_depleted_when_the_current_falls_to_zero() {
    let (mut w, c) = mana_world(true);
    set_mana(&mut w, c, 30.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    set_mana(&mut w, c, 0.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): the old value must be above 0 (FCOM / TEST AH,5 / JP at 0x006AFC21), so a
/// write from 0 to 0, or from below 0, raises nothing.
#[test]
fn on_mana_stamina_changed_0x006afb90_from_zero_raises_nothing() {
    let (mut w, c) = mana_world(true);
    set_mana(&mut w, c, 0.0);
    set_mana(&mut w, c, 0.0);
    Functions::new(&mut w).mana_changed(c, MANA_STAMINA, -4.0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): a current left above 0 (FCOMP / TEST AH,1 / JNZ at 0x006AFC30) raises
/// nothing, however far it fell.
#[test]
fn on_mana_stamina_changed_0x006afb90_left_above_zero_raises_nothing() {
    let (mut w, c) = mana_world(true);
    set_mana(&mut w, c, 30.0);
    set_mana(&mut w, c, 0.5);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): a creature with event 64 switched off (`IsEventEnabled` 0x00698490 not 1,
/// 0x006AFC48) gets nothing.
#[test]
fn on_mana_stamina_changed_0x006afb90_of_a_creature_with_the_event_off_raises_nothing() {
    let (mut w, c) = mana_world(true);
    w.get_mut(c).unwrap().disabled_events.insert(MANA_STAM_DEPLETED);
    set_mana(&mut w, c, 30.0);
    set_mana(&mut w, c, 0.0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): a set with no property 8 (0x006AFBF1, 0x006AFBFB) reads its current as 0.0
/// (FLDZ at 0x006AFC11), so an old value above 0 raises the event.
#[test]
fn on_mana_stamina_changed_0x006afb90_without_the_property_reads_zero_and_raises() {
    let (mut w, c) = mana_world(false);
    Functions::new(&mut w).mana_changed(c, MANA_STAMINA, 10.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): an old value that is NaN compares unordered with 0 (C0, C2 and C3 set, the
/// JP at 0x006AFC2A taken), so nothing is raised whatever the current.
#[test]
fn on_mana_stamina_changed_0x006afb90_of_a_nan_old_value_raises_nothing() {
    let (mut w, c) = mana_world(true);
    set_mana(&mut w, c, 0.0);
    Functions::new(&mut w).mana_changed(c, MANA_STAMINA, f32::NAN);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): a current that is NaN compares unordered with 0, which sets C0, so the
/// JNZ at 0x006AFC39 is taken: it is not at or below 0 and nothing is raised.
#[test]
fn on_mana_stamina_changed_0x006afb90_of_a_nan_current_raises_nothing() {
    let (mut w, c) = mana_world(true);
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((MANA_STAMINA, crate::world::properties::CURRENT), f32::NAN);
    Functions::new(&mut w).mana_changed(c, MANA_STAMINA, 10.0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// SetCreatureManaOrStamina (0x0066CD00) on a creature: property 8's current becomes the int (FILD, 0x0066CD5A), as
/// GetCreatureMana reads it back.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_sets_the_current() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(12)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(12)]);
    assert_eq!(w.get(c).unwrap().properties.get(&(MANA_STAMINA, CURRENT)), Some(&12.0));
}

/// The depletable's own SetCurrent (slot +0x2C, 0x0066CDAA) holds the value within 0 and the total: above the maximum
/// stores the maximum, a negative value 0; the base and modifier stay.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_holds_the_current_within_the_minimum_and_the_total() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(55)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(30)]);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(-5)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)]);
    let o = w.get(c).unwrap();
    assert_eq!(o.properties.get(&(MANA_STAMINA, BASE)), Some(&30.0));
    assert_eq!(
        o.properties.get(&(MANA_STAMINA, crate::world::properties::MODIFIER)),
        None
    );
}

/// The handler calls the property's slot itself, not `CCCreatureStats::SetCurrent` (0x0071B320): no
/// `NotifyPropertyChanged`, so taking the current from above 0 to 0 queues no MANA_STAM_DEPLETED, by either command.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_raises_no_mana_stam_depleted() {
    for command in [SET_CREATURE_MANA, SET_CREATURE_STAMINA] {
        let (mut w, c) = mana_world(true);
        set_mana(&mut w, c, 30.0);
        depleted_creators(&mut w, c);
        call(&mut w, c, command, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)]);
        assert!(depleted_creators(&mut w, c).is_empty(), "command {command}");
    }
}

/// SetCreatureMana and SetCreatureStamina are one handler: either writes property 8, which both getters read.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_is_one_property_for_both_commands() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(9)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(9)]);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(21)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(21)]);
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for is left as it is (the `JZ` at 0x0066CD46), and the
/// handler pushes nothing.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_leaves_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, BASE), 30.0);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, CURRENT), 20.0);
    assert!(call(&mut w, c, SET_CREATURE_MANA, &[O(p), I(5)]).is_empty());
    assert_eq!(w.get(p).unwrap().properties.get(&(MANA_STAMINA, CURRENT)), Some(&20.0));
    assert!(call(&mut w, c, SET_CREATURE_STAMINA, &[O(OBJECT_INVALID), I(5)]).is_empty());
}

/// GetCreatureMaxManaOrStamina (0x0066CDC0) answers property 8's total (slot +0xC, `GetTotal`, 0x0066CE4C): the base and
/// the modifier, whatever the current.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_answers_the_total_not_the_current() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(4)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(6.0), I(crate::world::properties::MODIFIER)],
    );
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(36)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(4)]);
}

/// The total is truncated toward zero (`_ftol2_sse` at 0x0066CE5A): 30.7 answers 30.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_truncates_the_total() {
    let (mut w, c) = mana_world(true);
    w.get_mut(c).unwrap().properties.insert((MANA_STAMINA, BASE), 30.7);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]), [I(30)]);
}

/// GetCreatureMaxMana and GetCreatureMaxStamina are one handler: both answer property 8's total, a warrior's and a
/// mage's alike.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_is_one_property_whatever_the_class() {
    for class in [1.0, 2.0] {
        let (mut w, c) = mana_world(true);
        w.get_mut(c).unwrap().properties.insert((27, BASE), class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(25)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]),
            [I(25)],
            "class {class}"
        );
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]),
            [I(25)],
            "class {class}"
        );
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (EDI's `OR -1` at 0x0066CDEE), a placeable
/// with a property 8 of its own too.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_answers_minus_1_for_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, BASE), 30.0);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(o)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(o)]), [I(-1)]);
    }
}

/// GetCreatureAttribute (0x0066D0A0) pops the object, the property, then the value type (0x0066CF6E, 0x0066CF8C,
/// 0x0066CFA8 in the helper 0x0066CF60) and pushes one int (0x0066D0C7) over what was under its arguments.
#[test]
fn get_creature_attribute_0x0066d0a0_pops_object_property_type_and_pushes_one_int() {
    let (mut w, c) = mana_world(true);
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(I(TOTAL)),
        Op::Const(I(MANA_STAMINA)),
        Op::Const(O(c)),
        Op::Action {
            command: GET_CREATURE_ATTRIBUTE,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(7), I(30)]);
}

/// The helper's jump table (0x0066CFEF): 1 the total (0x006435C0), 2 the base (0x006436B0), 3 the current (0x006437A0),
/// 4 the modifier (0x00643890).
#[test]
fn get_creature_attribute_0x0066d0a0_answers_total_base_current_modifier_by_type() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    let x = w.get_mut(c).unwrap();
    x.properties.insert((MANA_STAMINA, MODIFIER), 6.0);
    x.properties.insert((MANA_STAMINA, CURRENT), 11.0);
    let ask = |w: &mut World, kind: i32| call(w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(kind)]);
    assert_eq!(ask(&mut w, TOTAL), [I(36)]);
    assert_eq!(ask(&mut w, BASE), [I(30)]);
    assert_eq!(ask(&mut w, CURRENT), [I(11)]);
    assert_eq!(ask(&mut w, MODIFIER), [I(6)]);
}

/// The float is truncated toward zero (`_ftol2_sse` at 0x0066D0BB): 7.9 answers 7, -2.5 answers -2.
#[test]
fn get_creature_attribute_0x0066d0a0_truncates_toward_zero() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    let x = w.get_mut(c).unwrap();
    x.properties.insert((MANA_STAMINA, CURRENT), 7.9);
    x.properties.insert((MANA_STAMINA, MODIFIER), -2.5);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(CURRENT)]),
        [I(7)]
    );
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(MODIFIER)]),
        [I(-2)]
    );
}

/// A value type outside 1 to 4 leaves the helper's -1.0 (0x00AE2E00, the JA at 0x0066CFE9): -1.
#[test]
fn get_creature_attribute_0x0066d0a0_answers_minus_1_for_a_type_outside_1_to_4() {
    let (mut w, c) = mana_world(true);
    for kind in [0, 5, -1, 100] {
        assert_eq!(
            call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(kind)]),
            [I(-1)],
            "type {kind}"
        );
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (the JZ at 0x0066CFC3), a placeable holding
/// property 8 too.
#[test]
fn get_creature_attribute_0x0066d0a0_answers_minus_1_for_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, BASE), 30.0);
    for o in [p, item, OBJECT_INVALID] {
        for kind in [TOTAL, BASE, CURRENT] {
            assert_eq!(
                call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(o), I(MANA_STAMINA), I(kind)]),
                [I(-1)]
            );
        }
    }
}

/// GetCreatureAttribute pushes the helper's value as an int; GetCreatureProperty (0x0066D0E0) pushes the same helper's
/// float: a total of 12.75 is 12 here and 12.75 there.
#[test]
fn get_creature_attribute_0x0066d0a0_is_the_int_of_get_creature_property() {
    let (mut w, c) = mana_world(true);
    w.get_mut(c).unwrap().properties.insert((MANA_STAMINA, BASE), 12.75);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(TOTAL)]),
        [I(12)]
    );
    assert_eq!(
        call(&mut w, c, GET_CREATURE_PROPERTY, &[O(c), I(MANA_STAMINA), I(TOTAL)]),
        [F(12.75)]
    );
}

/// SetCreatureMaxManaOrStamina (0x0066CE90) pops the object (0x0066CE9D), then the int (0x0066CEBC), and pushes nothing:
/// a value under its two arguments is left alone on the stack.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_pops_the_object_then_the_int_and_pushes_nothing() {
    let (mut w, c) = mana_world(true);
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(I(12)),
        Op::Const(O(c)),
        Op::Action {
            command: SET_CREATURE_MAX_MANA,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(7)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(12)]);
}

/// On a creature, property 8's base becomes the int (FILD at 0x0066CEEA, the property's SetBase, slot +0x10, at
/// 0x0066CF3A); the modifier held stays and adds to the total.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_sets_the_base_and_keeps_the_modifier() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(6.0), I(MODIFIER)],
    );
    assert!(call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(40)]).is_empty());
    let o = w.get(c).unwrap();
    assert_eq!(o.properties.get(&(MANA_STAMINA, BASE)), Some(&40.0));
    assert_eq!(o.properties.get(&(MANA_STAMINA, MODIFIER)), Some(&6.0));
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(46)]);
}

/// The depletable's SetBase (0x0079C860) sets its current again within the new total: a lower maximum pulls the current
/// down to it, a higher one leaves the current where it was.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_pulls_the_current_down_but_does_not_fill_it() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(20)]);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(15)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(15)]);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(50)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(50)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(15)]);
}

/// The handler calls the property's own SetBase (slot +0x10, 0x0066CF3A), not `CCCreatureStats::SetBase` (0x0071B230): no
/// `NotifyPropertyChanged`, so a maximum of 0 taking a current above 0 down to 0 queues no MANA_STAM_DEPLETED, by either
/// command, though the event is enabled.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_raises_no_mana_stam_depleted() {
    for command in [SET_CREATURE_MAX_MANA, SET_CREATURE_MAX_STAMINA] {
        let (mut w, c) = mana_world(true);
        set_mana(&mut w, c, 30.0);
        depleted_creators(&mut w, c);
        call(&mut w, c, command, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)]);
        assert!(depleted_creators(&mut w, c).is_empty(), "command {command}");
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for is left as it is (the `JZ` at 0x0066CED6), a placeable
/// with a property 8 of its own too, and nothing is pushed.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_leaves_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, BASE), 30.0);
    w.get_mut(p).unwrap().properties.insert((MANA_STAMINA, CURRENT), 20.0);
    for command in [SET_CREATURE_MAX_MANA, SET_CREATURE_MAX_STAMINA] {
        assert!(call(&mut w, c, command, &[O(p), I(5)]).is_empty());
        assert!(call(&mut w, c, command, &[O(item), I(5)]).is_empty());
        assert!(call(&mut w, c, command, &[O(OBJECT_INVALID), I(5)]).is_empty());
    }
    let o = w.get(p).unwrap();
    assert_eq!(o.properties.get(&(MANA_STAMINA, BASE)), Some(&30.0));
    assert_eq!(o.properties.get(&(MANA_STAMINA, CURRENT)), Some(&20.0));
    assert!(w.get(item).unwrap().properties.is_empty());
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
}

/// SetCreatureMaxMana and SetCreatureMaxStamina are one handler: either sets property 8's base, a warrior's and a mage's
/// alike, and both getters read it.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_is_one_property_for_both_commands_whatever_the_class() {
    for class in [1.0, 2.0] {
        let (mut w, c) = mana_world(true);
        w.get_mut(c).unwrap().properties.insert((27, BASE), class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(22)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]),
            [I(22)],
            "class {class}"
        );
        call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(17)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]),
            [I(17)],
            "class {class}"
        );
    }
}

/// The death-duration effects `o` holds.
fn death_effects(w: &World, o: u32) -> usize {
    w.get(o)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH && !e.invalid)
        .count()
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00) returns at once with no creature behind the stats (stats+0x5C,
/// `TEST ECX, ECX; JZ` at 0x00719A03): a placeable's property 8 falling from above 0 to 0 raises no MANA_STAM_DEPLETED,
/// and its health written to 0 gets no death effect.
#[test]
fn notify_property_changed_0x00719a00_of_a_non_creature_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = mana_world(true);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = &mut w.get_mut(p).unwrap().properties;
    props.insert((MANA_STAMINA, BASE), 30.0);
    props.insert((MANA_STAMINA, CURRENT), 0.0);
    props.insert((HEALTH, BASE), 50.0);
    props.insert((HEALTH, CURRENT), 50.0);
    Functions::new(&mut w).mana_changed(p, MANA_STAMINA, 10.0);
    assert!(depleted_creators(&mut w, p).is_empty());
    Functions::new(&mut w).set_property(p, HEALTH, CURRENT, 0.0);
    assert_eq!(death_effects(&w, p), 0);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): property 7 goes to `OnHealthChanged` (0x006BC4B0) with the
/// writer's flag (0x00719A25-0x00719A32). `SetCreatureProperty`'s flag 1 kills with a death effect; an update with flag 0
/// takes the health to 0 without one.
#[test]
fn notify_property_changed_0x00719a00_hands_health_its_flag() {
    use crate::world::properties::{BASE, CURRENT};
    let mut w = World::default();
    let c = creature(&mut w);
    Functions::new(&mut w).set_property(c, HEALTH, BASE, 50.0);
    Functions::new(&mut w).set_property(c, HEALTH, CURRENT, 50.0);
    Functions::new(&mut w).update_property(c, HEALTH, CURRENT, -100.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);

    let mut w = World::default();
    let c = creature(&mut w);
    Functions::new(&mut w).set_property(c, HEALTH, BASE, 50.0);
    Functions::new(&mut w).set_property(c, HEALTH, CURRENT, 50.0);
    Functions::new(&mut w).set_property(c, HEALTH, CURRENT, 0.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): property 8 goes to `OnManaStaminaChanged` (0x006AFB90) with the old
/// value (0x00719A10-0x00719A1D): an update taking a creature's current from above 0 to 0 raises MANA_STAM_DEPLETED once.
#[test]
fn notify_property_changed_0x00719a00_hands_mana_its_old_value() {
    let (mut w, c) = mana_world(true);
    set_mana(&mut w, c, 30.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    Functions::new(&mut w).update_property(c, MANA_STAMINA, crate::world::properties::CURRENT, -30.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): a property neither 7 nor 8 notifies nothing (`SUB EAX, 1; JNZ` at
/// 0x00719A13): with the mana and health currents already at 0, a write of another property raises no MANA_STAM_DEPLETED
/// and applies no death effect.
#[test]
fn notify_property_changed_0x00719a00_of_another_property_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = mana_world(true);
    let props = &mut w.get_mut(c).unwrap().properties;
    props.insert((MANA_STAMINA, CURRENT), 0.0);
    props.insert((HEALTH, BASE), 50.0);
    props.insert((HEALTH, CURRENT), 0.0);
    Functions::new(&mut w).set_property(c, 1, BASE, 0.0);
    Functions::new(&mut w).mana_changed(c, 1, 10.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    assert_eq!(death_effects(&w, c), 0);
}

/// Fixture: an attribute that is neither health nor mana or stamina.
const SET_MODIFIER_OTHER: i32 = 1;

/// A world whose properties.gda rows hold health (7) and mana or stamina (8) as depletables from 0, and an attribute
/// (`SET_MODIFIER_OTHER`), each from 0 to 999; and a creature in it with health 50 of 50 and mana 30 of 30. The queue is
/// left empty.
fn set_modifier_world() -> (World, u32) {
    use crate::world::properties::{BASE, CURRENT, Kind, Row, Rows};
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let mut rows = Rows::new();
    rows.insert(SET_MODIFIER_OTHER, row(Kind::Attribute));
    rows.insert(HEALTH, row(Kind::Depletable));
    rows.insert(MANA_STAMINA, row(Kind::Depletable));
    let mut w = World::default();
    w.property_rows = Some(Arc::new(rows));
    let c = creature(&mut w);
    let mut f = Functions::new(&mut w);
    f.set_property(c, HEALTH, BASE, 50.0);
    f.set_property(c, HEALTH, CURRENT, 50.0);
    f.set_property(c, MANA_STAMINA, BASE, 30.0);
    f.set_property(c, MANA_STAMINA, CURRENT, 30.0);
    depleted_creators(&mut w, c);
    (w, c)
}

/// `SetCreatureProperty`'s modifier: `CCCreatureStats::SetModifier` 0x0071B280 with flag 1 (0x00669982).
fn set_modifier(w: &mut World, o: u32, p: i32, value: f32) {
    Functions::new(w).set_property(o, p, crate::world::properties::MODIFIER, value);
}

fn current(w: &mut World, o: u32, p: i32) -> f32 {
    Functions::new(w)
        .property(o, p, crate::world::properties::CURRENT)
        .unwrap()
}

/// `CCCreatureStats::SetModifier` 0x0071B280 writes the modifier through `CreatureProperties::SetModifier` (0x0071B2A6),
/// and a depletable's current is then kept within its new total.
#[test]
fn set_modifier_0x0071b280_writes_the_modifier_and_keeps_the_current_within_the_total() {
    use crate::world::properties::{MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    set_modifier(&mut w, c, HEALTH, -20.0);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, MODIFIER), Some(-20.0));
    assert_eq!(f.property(c, HEALTH, TOTAL), Some(30.0));
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::SetModifier` 0x0071B280: the health read before the write (GetCurrent, 0x0071B292) is handed to
/// `NotifyPropertyChanged(7, old, 1)` (0x0071B2BB). A modifier that takes the health from above 0 to 0 kills the creature,
/// and the script's flag 1 applies the death effect (`OnHealthChanged` 0x006BC4B0).
#[test]
fn set_modifier_0x0071b280_that_takes_health_to_zero_kills() {
    let (mut w, c) = set_modifier_world();
    set_modifier(&mut w, c, HEALTH, -50.0);
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
}

/// `OnHealthChanged` (0x006BC4B0, FCOM at 0x006BC4D2) compares the old health as the float `SetModifier` read, against the
/// new health as an int (slot 0x120). A creature at 0.5 is alive before the write, and its health reads 0 after it, so even a
/// modifier that leaves its current where it is kills it.
#[test]
fn set_modifier_0x0071b280_compares_the_old_health_as_a_float() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    set_modifier(&mut w, c, HEALTH, 0.0);
    assert_eq!(current(&mut w, c, HEALTH), 0.5);
    assert_eq!(death_effects(&w, c), 1);

    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    set_modifier(&mut w, c, HEALTH, -49.7);
    assert!(current(&mut w, c, HEALTH) > 0.0);
    assert_eq!(death_effects(&w, c), 1, "0.5 falling to 0.3 is a death");
}

/// `CCCreatureStats::SetModifier` 0x0071B280 never raises a health from 0: a depletable's current is only clamped down to its
/// total. So a dead creature's health old value is 0, its new one 0, and `OnHealthChanged` (0x006BC4B0) goes down neither
/// branch: no death effect is added and the creature stays dead.
#[test]
fn set_modifier_0x0071b280_leaves_a_dead_creature_dead_without_another_death() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.0);
    set_modifier(&mut w, c, HEALTH, 100.0);
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::SetModifier` 0x0071B280: `NotifyPropertyChanged(8, old, 1)` (0x0071B2BB) with the mana or stamina from
/// before the write. A modifier that takes it from above 0 to 0 raises MANA_STAM_DEPLETED once (`OnManaStaminaChanged`
/// 0x006AFB90).
#[test]
fn set_modifier_0x0071b280_that_takes_mana_to_zero_raises_depleted() {
    let (mut w, c) = set_modifier_world();
    set_modifier(&mut w, c, MANA_STAMINA, -10.0);
    assert!(depleted_creators(&mut w, c).is_empty());
    set_modifier(&mut w, c, MANA_STAMINA, -30.0);
    assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreatureStats::SetModifier` 0x0071B280 notifies the property it wrote, and `NotifyPropertyChanged` (0x00719A0B-0x00719A13)
/// handles only 7 and 8. Another property's modifier does not touch health, even for a creature at 0.5 health, which
/// would die if health were notified.
#[test]
fn set_modifier_0x0071b280_of_another_property_does_not_notify_health() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    set_modifier(&mut w, c, SET_MODIFIER_OTHER, 5.0);
    assert_eq!(
        Functions::new(&mut w).property(c, SET_MODIFIER_OTHER, crate::world::properties::MODIFIER),
        Some(5.0)
    );
    assert_eq!(death_effects(&w, c), 0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 with the caller's flag: 1 from `UpdateCreatureProperty` (0x00669A61) and
/// from the passives (`ApplyPassive`, 0x0071B82F) and an item's stats (`ApplyItemStats`, 0x0071B582), 0 from the engine's
/// effects.
fn add_modifier(w: &mut World, o: u32, p: i32, value: f32, flag: bool) {
    Functions::new(w).update_property_flagged(o, p, crate::world::properties::MODIFIER, value, flag);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 adds to the modifier (`CreatureProperties::AddModifier` 0x0071B2F6), so two
/// adds accumulate, and a depletable's current is kept within its new total.
#[test]
fn add_modifier_0x0071b2d0_accumulates_and_keeps_the_current_within_the_total() {
    use crate::world::properties::{MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    add_modifier(&mut w, c, HEALTH, -10.0, true);
    add_modifier(&mut w, c, HEALTH, -15.0, true);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, MODIFIER), Some(-25.0));
    assert_eq!(f.property(c, HEALTH, TOTAL), Some(25.0));
    assert_eq!(current(&mut w, c, HEALTH), 25.0);
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0: the health read before the add (GetCurrent 0x0071B2E2) is handed to
/// `NotifyPropertyChanged(7, old, flag)` (0x0071B30B). An add that takes it from above 0 to 0, with `UpdateCreatureProperty`'s
/// flag 1, kills the creature with a death effect.
#[test]
fn add_modifier_0x0071b2d0_that_takes_health_to_zero_kills() {
    let (mut w, c) = set_modifier_world();
    add_modifier(&mut w, c, HEALTH, -50.0, true);
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 hands its caller's flag to `NotifyPropertyChanged` (0x0071B2FF-0x0071B303). With
/// the engine's flag 0, health taken to 0 leaves the creature dead, but `OnHealthChanged` (0x006BC4F7) applies no death effect.
#[test]
fn add_modifier_0x0071b2d0_hands_on_its_callers_flag() {
    let (mut w, c) = set_modifier_world();
    add_modifier(&mut w, c, HEALTH, -50.0, false);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// `OnHealthChanged` (0x006BC4B0, FCOM at 0x006BC4D2) compares the old health as the float `AddModifier` read, against the new
/// health as an int. A creature at 0.5 is alive before the add and reads 0 after it, so even an add of 0 kills it.
#[test]
fn add_modifier_0x0071b2d0_compares_the_old_health_as_a_float() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    add_modifier(&mut w, c, HEALTH, 0.0, true);
    assert_eq!(current(&mut w, c, HEALTH), 0.5);
    assert_eq!(death_effects(&w, c), 1);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0: `NotifyPropertyChanged(8, old, flag)` with the mana or stamina from before
/// the add. An add taking it from above 0 to 0 raises MANA_STAM_DEPLETED once; one leaving it above 0 raises nothing.
#[test]
fn add_modifier_0x0071b2d0_that_takes_mana_to_zero_raises_depleted() {
    let (mut w, c) = set_modifier_world();
    add_modifier(&mut w, c, MANA_STAMINA, -10.0, false);
    assert!(depleted_creators(&mut w, c).is_empty());
    add_modifier(&mut w, c, MANA_STAMINA, -20.0, false);
    assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 notifies the property it wrote, and `NotifyPropertyChanged`
/// (0x00719A0B-0x00719A13) handles only 7 and 8. Another property's add does not kill a creature at 0.5 health.
#[test]
fn add_modifier_0x0071b2d0_of_another_property_does_not_notify_health() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    add_modifier(&mut w, c, SET_MODIFIER_OTHER, 5.0, true);
    assert_eq!(death_effects(&w, c), 0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `CCCreatureStats::AddModifier` 0x0071B2D0 on a non-creature: `NotifyPropertyChanged` returns with no creature behind the
/// stats (0x00719A03). A placeable's health and mana taken to 0 by an add get no death effect and raise nothing.
#[test]
fn add_modifier_0x0071b2d0_of_a_non_creature_notifies_nothing() {
    use crate::world::properties::{BASE, CURRENT};
    let (mut w, c) = set_modifier_world();
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = &mut w.get_mut(p).unwrap().properties;
    props.insert((HEALTH, BASE), 50.0);
    props.insert((HEALTH, CURRENT), 50.0);
    props.insert((MANA_STAMINA, BASE), 30.0);
    props.insert((MANA_STAMINA, CURRENT), 30.0);
    add_modifier(&mut w, p, HEALTH, -50.0, true);
    add_modifier(&mut w, p, MANA_STAMINA, -30.0, true);
    assert_eq!(current(&mut w, p, HEALTH), 0.0);
    assert_eq!(current(&mut w, p, MANA_STAMINA), 0.0);
    assert_eq!(death_effects(&w, p), 0);
    assert!(depleted_creators(&mut w, p).is_empty());
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 with the caller's flag: 1 from `UpdateCreatureProperty` (0x00669A87).
fn add_to_current(w: &mut World, o: u32, p: i32, value: f32, flag: bool) {
    Functions::new(w).update_property_flagged(o, p, crate::world::properties::CURRENT, value, flag);
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 adds the value to the current (`CreatureProperties::AddCurrent` 0x0071A710 at
/// 0x0071B396): two adds accumulate, the sum is kept within 0 and the total, and the base and modifier stay.
#[test]
fn add_to_current_0x0071b370_adds_to_the_current_within_the_total() {
    use crate::world::properties::{BASE, MODIFIER};
    let (mut w, c) = set_modifier_world();
    add_to_current(&mut w, c, HEALTH, -15.0, true);
    add_to_current(&mut w, c, HEALTH, -5.0, true);
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    add_to_current(&mut w, c, HEALTH, 100.0, true);
    assert_eq!(current(&mut w, c, HEALTH), 50.0, "held at the total");
    add_to_current(&mut w, c, MANA_STAMINA, -100.0, true);
    assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0, "held at 0");
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, BASE), Some(50.0));
    assert_eq!(f.property(c, HEALTH, MODIFIER).unwrap_or(0.0), 0.0);
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 hands `NotifyPropertyChanged` (0x0071B3AB) the current read before the add
/// (0x0071B382): health taken from 50 to 0 is a death, one death effect; a further add at 0 is no new death; an add back
/// above 0 with the flag 1 revives, the death effect removed.
#[test]
fn add_to_current_0x0071b370_notifies_with_the_current_from_before() {
    let (mut w, c) = set_modifier_world();
    add_to_current(&mut w, c, HEALTH, -50.0, true);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
    add_to_current(&mut w, c, HEALTH, -10.0, true);
    assert_eq!(death_effects(&w, c), 1, "dead before the add: no death again");
    add_to_current(&mut w, c, HEALTH, 20.0, true);
    assert_eq!(w.health_of(c), 20);
    assert!(!w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0, "revived with the flag 1");
}

/// The old current is the float `GetCurrent` read (FSTP at 0x0071B387): a creature at 0.5 is alive before the add and reads
/// 0 after it, so even an add of 0 kills it.
#[test]
fn add_to_current_0x0071b370_compares_the_old_health_as_a_float() {
    let (mut w, c) = set_modifier_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.5);
    add_to_current(&mut w, c, HEALTH, 0.0, true);
    assert_eq!(death_effects(&w, c), 1);
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 hands its caller's flag to `NotifyPropertyChanged` (0x0071B3A3): with the flag
/// 0, health taken to 0 leaves the creature dead but applies no death effect.
#[test]
fn add_to_current_0x0071b370_hands_on_its_callers_flag() {
    let (mut w, c) = set_modifier_world();
    add_to_current(&mut w, c, HEALTH, -50.0, false);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0);
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370: mana or stamina taken from above 0 to 0 notifies property 8 with the old
/// current, raising MANA_STAM_DEPLETED once; an add that leaves it above 0 raises nothing.
#[test]
fn add_to_current_0x0071b370_that_takes_mana_to_zero_raises_depleted() {
    let (mut w, c) = set_modifier_world();
    add_to_current(&mut w, c, MANA_STAMINA, -10.0, false);
    assert!(depleted_creators(&mut w, c).is_empty());
    add_to_current(&mut w, c, MANA_STAMINA, -20.0, false);
    assert_eq!(current(&mut w, c, MANA_STAMINA), 0.0);
    assert_eq!(depleted_creators(&mut w, c), [c]);
}

/// `CCCreatureStats::AddToCurrent` 0x0071B370 on an attribute, which keeps no current: `AddCurrent` stores nothing, and the
/// notification of that property (0x0071B3AB) touches neither health nor mana. A creature at 0.5 health is not killed.
#[test]
fn add_to_current_0x0071b370_of_a_property_without_a_current_stores_and_raises_nothing() {
    use crate::world::properties::CURRENT;
    let (mut w, c) = set_modifier_world();
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.5);
    add_to_current(&mut w, c, SET_MODIFIER_OTHER, 5.0, true);
    assert!(
        !w.get(c)
            .unwrap()
            .properties
            .contains_key(&(SET_MODIFIER_OTHER, CURRENT))
    );
    assert_eq!(death_effects(&w, c), 0);
    assert!(depleted_creators(&mut w, c).is_empty());
}

/// `UpdateCreatureProperty` (0x006699C0) calls `AddModifier` only for kind 4 and `AddToCurrent` only for kind 3; any other
/// kind returns at 0x00669A57 without a write or a notification. A creature at 0.5 health is not killed by an update of its
/// base, its total or a kind past 4, and nothing moves.
#[test]
fn update_creature_property_0x006699c0_of_another_kind_neither_writes_nor_notifies() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.5);
    for kind in [BASE, TOTAL, 0, 5] {
        call(
            &mut w,
            c,
            UPDATE_CREATURE_PROPERTY,
            &[O(c), I(HEALTH), F(-10.0), I(kind)],
        );
    }
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, BASE), Some(50.0));
    assert_eq!(f.property(c, HEALTH, MODIFIER).unwrap_or(0.0), 0.0);
    assert_eq!(current(&mut w, c, HEALTH), 0.5);
    assert_eq!(death_effects(&w, c), 0);
}

/// Kind 3 (`AddToCurrent` 0x0071B370, at 0x00669A97) adds the delta to the current; the base and modifier stay.
#[test]
fn update_creature_property_0x006699c0_kind_current_adds_to_the_current() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER};
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-20.0), I(CURRENT)],
    );
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, BASE), Some(50.0));
    assert_eq!(f.property(c, HEALTH, MODIFIER).unwrap_or(0.0), 0.0);
}

/// Kind 4 (`AddModifier` 0x0071B2D0, at 0x00669A71) adds the delta to the modifier: two updates sum, and the total falls.
#[test]
fn update_creature_property_0x006699c0_kind_modifier_adds_to_the_modifier() {
    use crate::world::properties::{BASE, MODIFIER, TOTAL};
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-5.0), I(MODIFIER)],
    );
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-10.0), I(MODIFIER)],
    );
    let mut f = Functions::new(&mut w);
    assert_eq!(f.property(c, HEALTH, MODIFIER), Some(-15.0));
    assert_eq!(f.property(c, HEALTH, BASE), Some(50.0));
    assert_eq!(f.property(c, HEALTH, TOTAL), Some(35.0));
}

/// Both updates notify with the flag 1 (`PUSH 1` at 0x00669A61 and 0x00669A87): a health taken to 0 is a death, its death
/// effect applied, by the current and by the modifier alike.
#[test]
fn update_creature_property_0x006699c0_notifies_with_the_flag_so_a_health_at_0_dies() {
    use crate::world::properties::{CURRENT, MODIFIER};
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-50.0), I(CURRENT)],
    );
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert_eq!(death_effects(&w, c), 1);
    let (mut w, c) = set_modifier_world();
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(-50.0), I(MODIFIER)],
    );
    assert_eq!(current(&mut w, c, HEALTH), 0.0);
    assert_eq!(death_effects(&w, c), 1);
}

/// Anything not a creature (`GetCreatureById` 0x005D58C0 null, 0x00669A37) is not updated, by either kind.
#[test]
fn update_creature_property_0x006699c0_leaves_anything_not_a_creature_alone() {
    use crate::world::properties::{BASE, CURRENT, MODIFIER};
    let (mut w, c) = set_modifier_world();
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let props = &mut w.get_mut(p).unwrap().properties;
    props.insert((HEALTH, BASE), 50.0);
    props.insert((HEALTH, CURRENT), 50.0);
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(p), I(HEALTH), F(-20.0), I(CURRENT)],
    );
    call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(p), I(HEALTH), F(-20.0), I(MODIFIER)],
    );
    let props = &w.get(p).unwrap().properties;
    assert_eq!(props.get(&(HEALTH, CURRENT)), Some(&50.0));
    assert_eq!(props.get(&(HEALTH, MODIFIER)), None);
}

/// The pops are object, property, delta, kind (0x006699CE to 0x00669A1C), and nothing is pushed (0x00669A9D): the property
/// named second is the one changed, by the float third, and the stack is left empty.
#[test]
fn update_creature_property_0x006699c0_pops_its_four_arguments_in_order_and_pushes_nothing() {
    use crate::world::properties::CURRENT;
    let (mut w, c) = set_modifier_world();
    let stack = call(
        &mut w,
        c,
        UPDATE_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(-7.0), I(CURRENT)],
    );
    assert!(stack.is_empty());
    assert_eq!(current(&mut w, c, MANA_STAMINA), 23.0);
    assert_eq!(current(&mut w, c, HEALTH), 50.0);
}

/// `CCCreature::SetCurrentHealth` (0x006A7DD0) as Paragon runs it: `CCCreatureStats::SetCurrent(7, value, flag)` (0x006A7DEF
/// `PUSH 0x7`, 0x006A7DFA), which is `Functions::set_property` of the health's current, with its flag 1.
fn set_current_health(w: &mut World, o: u32, value: i32) {
    Functions::new(w).set_property(o, HEALTH, crate::world::properties::CURRENT, value as f32);
}

/// `SetCurrentHealth` (0x006A7DD0) writes the int value, made a float (FILD at 0x006A7DE6), as property 7's current; the base
/// stays as it is, and a creature still above 0 gets no death effect.
#[test]
fn set_current_health_0x006a7dd0_writes_the_current_health() {
    use crate::world::properties::BASE;
    let (mut w, c) = set_modifier_world();
    set_current_health(&mut w, c, 30);
    assert_eq!(current(&mut w, c, HEALTH), 30.0);
    assert_eq!(w.health_of(c), 30);
    assert_eq!(Functions::new(&mut w).property(c, HEALTH, BASE), Some(50.0));
    assert_eq!(death_effects(&w, c), 0);
}

/// `SetCurrent` (0x0071B320) hands the health from before the write to `NotifyPropertyChanged` (0x0071B35B) with the caller's
/// flag: a living creature set to 0 with the flag 1 (`death_hold`, 0x006BE769 `PUSH 0x1; PUSH 0x0`) gets its death effect.
#[test]
fn set_current_health_0x006a7dd0_to_0_kills_a_living_creature() {
    let (mut w, c) = set_modifier_world();
    set_current_health(&mut w, c, 0);
    assert_eq!(w.health_of(c), 0);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 1);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(1)]);
}

/// The notification compares the health from before the write (0x0071B332 `GetCurrent` before 0x0071B346 `SetCurrent`): a
/// creature already at 0 set to 0 again is no new death and gets no second death effect; set above 0 with the flag 1 it is
/// revived and its death effect removed.
#[test]
fn set_current_health_0x006a7dd0_notifies_with_the_health_from_before() {
    let (mut w, c) = set_modifier_world();
    set_current_health(&mut w, c, 0);
    assert_eq!(death_effects(&w, c), 1);
    set_current_health(&mut w, c, 0);
    assert_eq!(death_effects(&w, c), 1, "dead before the write: no death again");
    set_current_health(&mut w, c, 20);
    assert_eq!(w.health_of(c), 20);
    assert!(!w.creature_dead(c));
    assert_eq!(
        death_effects(&w, c),
        0,
        "revived with the flag 1: the death effect removed"
    );
}

/// No stats (`SmartData::Attribute::Get` 0, `JZ` at 0x006A7DE0): nothing is written and nothing notified. An object that is
/// not there writes nothing, and the creature beside it keeps its health.
#[test]
fn set_current_health_0x006a7dd0_without_stats_does_nothing() {
    let (mut w, c) = set_modifier_world();
    set_current_health(&mut w, OBJECT_INVALID, 0);
    assert_eq!(w.health_of(c), 50);
    assert_eq!(death_effects(&w, c), 0);
}

/// The health handler's world: [`set_modifier_world`]'s creature (health 50 of 50) with another creature in its perception
/// list, the queue left empty. The making's own write of the health from 0 to 50 is a revive (0x006BC586), so the look-at
/// enable its hook queued is dropped here: the world starts with no look-at switch and no death notice.
fn health_handler_world() -> (World, u32) {
    let (mut w, c) = set_modifier_world();
    let area = w.get(c).unwrap().area;
    let seen = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.get_mut(c).unwrap().creature.perceived.push(seen);
    w.look_at_switches.clear();
    w.death_notices.clear();
    (w, c)
}

/// A write of the creature's health current to `value` by a writer with `flag`, notified with the current from before the
/// write (`CCCreatureStats::SetCurrent` 0x0071B320 into `NotifyPropertyChanged` 0x00719A00, then `OnHealthChanged`).
fn write_health(w: &mut World, c: u32, value: f32, flag: bool) {
    let old = current(w, c, HEALTH);
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), value);
    Functions::new(w).notify_property_changed(c, HEALTH, old, flag);
}

/// The creature dead as a stored health of 0 leaves it, with no handler run.
fn lay_dead(w: &mut World, c: u32) {
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), 0.0);
    assert!(w.creature_dead(c));
}

/// A SimulateDeath effect held by `c`.
fn simulating_death(w: &mut World, c: u32) {
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        id: 900,
        kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
        ..Default::default()
    });
}

/// `OnHealthChanged` (0x006BC4B0) takes a branch only across 0: the death needs the old float above 0 (0x006BC4DD) and the new
/// health at or below (0x006BC4EA), the revive the old at or below (0x006BC573) and the new above (0x006BC580). Alive to alive,
/// dead to dead and a NaN old health do nothing (0x006BC662): no death effect, the perception list kept.
#[test]
fn on_health_changed_0x006bc4b0_takes_a_branch_only_across_zero() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 20.0, true);
    assert_eq!(death_effects(&w, c), 0, "alive to alive");
    assert_eq!(w.get(c).unwrap().creature.perceived.len(), 1, "alive to alive");
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "alive to dead");
    w.get_mut(c).unwrap().creature.perceived.push(c);
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "dead to dead: no second death");
    assert_eq!(w.get(c).unwrap().creature.perceived, [c], "dead to dead");
    write_health(&mut w, c, 20.0, true);
    assert_eq!(death_effects(&w, c), 0, "dead to alive");

    let (mut w, c) = health_handler_world();
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((HEALTH, crate::world::properties::CURRENT), f32::NAN);
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 0, "a NaN old health goes down neither branch");
    assert_eq!(w.get(c).unwrap().creature.perceived.len(), 1);
}

/// The death applies a death effect (slot 0x50 at 0x006BC512) only with the writer's flag (0x006BC4F7) and on a creature that
/// is not immortal (slot 0x168 at 0x006BC503: a deathblow at the head of its commands counts as immortal).
#[test]
fn on_health_changed_0x006bc4b0_applies_a_death_effect_with_the_flag_unless_immortal() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "flag, mortal");
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0, "no flag");
    let (mut w, c) = health_handler_world();
    w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::DEATHBLOW,
        ..crate::game::commands::CommandData::default()
    });
    write_health(&mut w, c, 0.0, true);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0, "immortal");
}

/// The death clears the creature's perception list (`ClearPerceptionList` 0x006B8D20 at 0x006BC516), flag or not.
#[test]
fn on_health_changed_0x006bc4b0_clears_the_perception_list_at_a_death() {
    for flag in [true, false] {
        let (mut w, c) = health_handler_world();
        write_health(&mut w, c, 0.0, flag);
        assert!(w.get(c).unwrap().creature.perceived.is_empty(), "flag {flag}");
    }
}

/// A party member in the active party with Survival rank 3 and health 50, in `c`'s area; the tracking worked out with it.
fn tracking_member(w: &mut World, c: u32) -> u32 {
    let area = w.get(c).unwrap().area;
    let m = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
    let o = w.get_mut(m).unwrap();
    o.state.insert("follower_state", crate::game::party::membership::ACTIVE);
    o.abilities
        .extend([crate::game::combat::perception::SURVIVAL_ABILITY + 3]);
    o.properties.insert((HEALTH, crate::world::properties::BASE), 50.0);
    o.properties.insert((HEALTH, crate::world::properties::CURRENT), 50.0);
    w.party_state.joined.push(m);
    Functions::new(w).refresh_survival();
    assert_eq!(w.survival.rank, 3);
    m
}

/// A party member's death works the party's tracking out again (`UpdateSurvival` 0x00631F30 at 0x006BC533), without the dead
/// member: its rank no longer counts. Its revive works it out again (0x006BC5C5), the member counted again.
#[test]
fn on_health_changed_0x006bc4b0_works_a_members_tracking_out_again_at_death_and_revive() {
    let (mut w, c) = health_handler_world();
    let m = tracking_member(&mut w, c);
    write_health(&mut w, m, 0.0, false);
    assert_eq!(w.survival.rank, 0, "the dead member's rank no longer counts");
    write_health(&mut w, m, 20.0, false);
    assert_eq!(w.survival.rank, 3, "the revived member counts again");
}

/// The tracking is worked out again for a party member alone (+0x4F8, 0x006BC521 and 0x006BC5B3): a creature outside the
/// party dies and revives with the stored tracking as it was, a rank gained since by a member not counted.
#[test]
fn on_health_changed_0x006bc4b0_leaves_the_tracking_for_a_creature_outside_the_party() {
    let (mut w, c) = health_handler_world();
    let m = tracking_member(&mut w, c);
    w.get_mut(m)
        .unwrap()
        .abilities
        .extend([crate::game::combat::perception::SURVIVAL_ABILITY + 4]);
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.survival.rank, 3, "death");
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.survival.rank, 3, "revive");
}

/// The death runs slot 0x78 (`SEffectsHolder_OnDeath` 0x006B3620 at 0x006BC561: its notice to the host) unless a SimulateDeath
/// effect is held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC54D).
#[test]
fn on_health_changed_0x006bc4b0_runs_the_death_hook_unless_a_simulate_death_is_held() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.death_notices, [c]);
    let (mut w, c) = health_handler_world();
    simulating_death(&mut w, c);
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_dead(c));
    assert!(w.death_notices.is_empty(), "a SimulateDeath held: no death hook");
}

/// The revive first clears the commands the hard way (`ClearAllCommands(1, 0)` 0x0073C930 at 0x006BC58C): the queued ones go,
/// a static current one (the death's ExecuteEffect) stays.
#[test]
fn on_health_changed_0x006bc4b0_clears_the_queued_commands_at_a_revive() {
    use crate::game::commands::{CommandData, EXECUTE_EFFECT};
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    let o = w.get_mut(c).unwrap();
    o.current = Some(CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..CommandData::default()
    });
    o.commands.push_back(CommandData::default());
    write_health(&mut w, c, 20.0, false);
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty(), "the queue cleared");
    assert!(
        o.current.as_ref().is_some_and(|x| x.kind == EXECUTE_EFFECT),
        "the static current kept"
    );
}

/// The revive removes the death effects (slot 0x54 at 0x006BC5A1, `RemoveDeathEffects` 0x007A0D30) only with the writer's
/// flag (0x006BC596).
#[test]
fn on_health_changed_0x006bc4b0_removes_the_death_effects_at_a_revive_with_the_flag() {
    for (flag, left) in [(true, 0), (false, 1)] {
        let (mut w, c) = health_handler_world();
        write_health(&mut w, c, 0.0, true);
        assert_eq!(death_effects(&w, c), 1);
        write_health(&mut w, c, 20.0, flag);
        assert!(!w.creature_dead(c));
        assert_eq!(death_effects(&w, c), left, "flag {flag}");
    }
}

/// The revive puts the dead time (+0xC88) back to 0 (0x006BC5A9); a death leaves it as it is.
#[test]
fn on_health_changed_0x006bc4b0_resets_the_dead_time_at_a_revive() {
    let (mut w, c) = health_handler_world();
    w.get_mut(c).unwrap().creature.decay.dead_ms = 5000.0;
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.get(c).unwrap().creature.decay.dead_ms, 5000.0, "the death keeps it");
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.get(c).unwrap().creature.decay.dead_ms, 0.0, "the revive resets it");
}

/// The revive refreshes the creature's trigger membership (`RefreshTriggerMembership` 0x006B2F70 at 0x006BC5E4): the region
/// it stands in, which its death took it out of, holds it again, its ENTER queued in the call.
#[test]
fn on_health_changed_0x006bc4b0_puts_a_revived_creature_back_in_its_regions() {
    use crate::game::combat::aoe::{ENTER, refresh_trigger_membership};
    use crate::math::Vec2;
    let (mut w, c) = health_handler_world();
    let area = w.get(c).unwrap().area;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.get_mut(trigger).unwrap().script = "plate".into();
    w.triggers = vec![(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )];
    refresh_trigger_membership(&mut w, c);
    assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
    write_health(&mut w, c, 0.0, false);
    assert!(w.get(c).unwrap().creature.regions.is_empty());
    w.take_due_for_test();
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
    let kinds: Vec<i32> = w
        .take_due_for_test()
        .into_iter()
        .filter(|(to, _)| *to == trigger)
        .map(|(_, e)| e.kind)
        .collect();
    assert_eq!(kinds, [ENTER]);
}

/// The revive makes CREATURE_SPAWN_DEAD 0 where it is 1 (`ForScript_GetLocalInt` 0x00702E90 at 0x006BC60B, `== 1` at
/// 0x006BC610, `ForScript_SetLocalInt` 0x00703DB0 at 0x006BC631); any other value is left. A death does not touch it.
#[test]
fn on_health_changed_0x006bc4b0_clears_spawn_dead_1_at_a_revive() {
    use crate::game::effects::death::SPAWN_DEAD;
    for (value, after) in [(1, 0), (2, 2), (-1, -1), (0, 0)] {
        let (mut w, c) = health_handler_world();
        w.get_mut(c).unwrap().locals.set_int(SPAWN_DEAD, value);
        write_health(&mut w, c, 0.0, false);
        assert_eq!(
            w.get(c).unwrap().locals.ints.get(SPAWN_DEAD).copied().unwrap_or(0),
            value,
            "death, {value}"
        );
        write_health(&mut w, c, 20.0, false);
        assert_eq!(
            w.get(c).unwrap().locals.ints.get(SPAWN_DEAD).copied().unwrap_or(0),
            after,
            "revive, {value}"
        );
    }
}

/// The revive removes the valid innate effects of type 2 (`RemoveInnateType2Effects` 0x0069B830 at 0x006BC638): an innate
/// effect of another type and a type-2 effect of another duration stay.
#[test]
fn on_health_changed_0x006bc4b0_removes_the_innate_type_2_effects_at_a_revive() {
    use crate::game::effects::{DURATION_INNATE, DURATION_TEMPORARY, EffectData};
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    let effect = |id, kind, duration_type| EffectData {
        id,
        kind,
        duration_type,
        creator: c,
        ..EffectData::default()
    };
    w.get_mut(c).unwrap().effects = vec![
        effect(1, 2, DURATION_INNATE),
        effect(2, 2, DURATION_TEMPORARY),
        effect(3, 4, DURATION_INNATE),
    ]
    .into();
    write_health(&mut w, c, 20.0, false);
    let ids: Vec<i32> = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, [2, 3]);
}

/// The revive ends in slot 0x7C (`OnRevive` 0x006B3690 at 0x006BC655: the look-at enabled) unless a SimulateDeath effect is
/// held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC644).
#[test]
fn on_health_changed_0x006bc4b0_runs_the_revive_hook_unless_a_simulate_death_is_held() {
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.look_at_switches, [(c, true)]);
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    simulating_death(&mut w, c);
    write_health(&mut w, c, 20.0, false);
    assert!(!w.creature_dead(c));
    assert!(w.look_at_switches.is_empty(), "a SimulateDeath held: no revive hook");
}

/// apr_base's AppearanceRestrictionGroup (m2da 2) by row, 1 the group 0b0001, 2 the groups 0b0110, any other row 0; and
/// abi_base (m2da 1): 200 and 201 conditioned on the appearance group alone (Conditions 0x100), their Condition_AppGroup
/// 0b0010 and 0b1000.
struct GroupRows;

impl crate::world::game::Data for GroupRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (2, "AppearanceRestrictionGroup", 1) => Some(0b0001),
            (2, "AppearanceRestrictionGroup", 2) => Some(0b0110),
            (2, "AppearanceRestrictionGroup", _) => Some(0),
            (1, "Conditions", 200 | 201) => Some(0x100),
            (1, "Condition_AppGroup", 200) => Some(0b0010),
            (1, "Condition_AppGroup", 201) => Some(0b1000),
            (1, _, 200 | 201) => Some(0),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The appearance-group bit of `ForScript_CanUseConditionedAbility` (0x0071C310).
const APPEARANCE_GROUP_CONDITION: i32 = 0x100;

/// `use_conditions` of `ability` for `c`, asked the appearance group, with [`GroupRows`].
fn group_conditions(w: &World, c: u32, ability: i32, asked: i32) -> (bool, Option<i32>) {
    super::use_conditions(
        w,
        Some(&GroupRows),
        &crate::world::properties::Rows::default(),
        c,
        ability,
        asked,
    )
}

/// `CCCreatureAppearance::GetRestrictionGroup` (0x0071A210) answers the AppearanceRestrictionGroup cell (+0x9C, 0x0071A21F)
/// of the creature's current apr_base row: a change of appearance changes the group 0x0071C310 tests.
#[test]
fn get_restriction_group_0x0071a210_reads_the_current_appearance_row() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().appearance = 2;
    assert_eq!(
        group_conditions(&w, c, 200, APPEARANCE_GROUP_CONDITION),
        (true, None),
        "row 2"
    );
    w.get_mut(c).unwrap().appearance = 1;
    assert_eq!(
        group_conditions(&w, c, 200, APPEARANCE_GROUP_CONDITION),
        (false, Some(REASON_APPEARANCE_GROUP)),
        "row 1"
    );
    w.get_mut(c).unwrap().appearance = 2;
    assert_eq!(
        group_conditions(&w, c, 200, APPEARANCE_GROUP_CONDITION),
        (true, None),
        "row 2 again"
    );
}

/// `ForScript_CanUseConditionedAbility` (0x0071C310) passes the group bit only when Condition_AppGroup & the group
/// (`GetRestrictionGroup` 0x0071A210) is not 0 (0x0071C4BA), else refuses with the group's reason (0x5D8BE).
#[test]
fn get_restriction_group_0x0071a210_passes_only_a_shared_group_bit() {
    let mut w = World::default();
    let c = creature(&mut w);
    let refused = (false, Some(REASON_APPEARANCE_GROUP));
    for (row, ability, answer) in [
        (2, 200, (true, None)),
        (2, 201, refused),
        (1, 200, refused),
        (1, 201, refused),
        (3, 200, refused),
    ] {
        w.get_mut(c).unwrap().appearance = row;
        assert_eq!(
            group_conditions(&w, c, ability, APPEARANCE_GROUP_CONDITION),
            answer,
            "row {row}, ability {ability}"
        );
    }
}

/// The row is the appearance word at +0x58, zero-extended (`MOVZX` at 0x0071A210): SetAppearanceType keeps the row's low 16
/// bits (0x00674C80), so 65536 + 2 is row 2 and its group.
#[test]
fn get_restriction_group_0x0071a210_reads_the_rows_low_sixteen_bits() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().appearance = 1;
    call(&mut w, c, SET_APPEARANCE_TYPE, &[O(c), I(65536 + 2), I(0)]);
    assert_eq!(w.get(c).unwrap().appearance, 2);
    assert_eq!(group_conditions(&w, c, 200, APPEARANCE_GROUP_CONDITION), (true, None));
}

/// The group is read from the appearance alone: the creature's class and weapons change nothing, and with the group bit
/// not asked (or no conditions asked) a creature of no group is not refused for it.
#[test]
fn get_restriction_group_0x0071a210_is_asked_only_for_the_group_bit() {
    use crate::world::properties::BASE;
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().appearance = 3;
    for asked in [0, 0x1, 0xE00] {
        assert_eq!(group_conditions(&w, c, 200, asked), (true, None), "asked {asked:#x}");
    }
    w.get_mut(c).unwrap().appearance = 2;
    for class in [1.0, 2.0, 3.0] {
        w.get_mut(c).unwrap().properties.insert((27, BASE), class);
        assert_eq!(
            group_conditions(&w, c, 200, APPEARANCE_GROUP_CONDITION),
            (true, None),
            "class {class}"
        );
    }
}

/// A held SimulateDeath skips only the hooks: `HasSimulateDeath(0)` is asked after every other step of the death (0x006BC54D,
/// after `ClearPerceptionList` at 0x006BC516) and of the revive (0x006BC644, after the command clear at 0x006BC58C, the dead
/// time at 0x006BC5A9 and the CREATURE_SPAWN_DEAD write at 0x006BC631), so those steps run with one held.
#[test]
fn on_health_changed_0x006bc4b0_a_simulate_death_skips_the_hooks_alone() {
    use crate::game::effects::death::SPAWN_DEAD;
    let (mut w, c) = health_handler_world();
    simulating_death(&mut w, c);
    write_health(&mut w, c, 0.0, false);
    assert!(
        w.get(c).unwrap().creature.perceived.is_empty(),
        "the death's list clear"
    );
    assert!(w.death_notices.is_empty(), "no death hook");

    let o = w.get_mut(c).unwrap();
    o.creature.decay.dead_ms = 5000.0;
    o.locals.set_int(SPAWN_DEAD, 1);
    o.commands.push_back(crate::game::commands::CommandData::default());
    write_health(&mut w, c, 20.0, false);
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty(), "the revive's command clear");
    assert_eq!(o.creature.decay.dead_ms, 0.0, "the revive's dead time");
    assert_eq!(
        o.locals.ints.get(SPAWN_DEAD),
        Some(&0),
        "the revive's CREATURE_SPAWN_DEAD"
    );
    assert!(w.look_at_switches.is_empty(), "no revive hook");
}

/// Fixture for `ForScript_CanUseConditionedAbility` (0x0071C310): abi_base (table 1) rows whose id is their Conditions,
/// Condition_AppGroup 0b10 and Condition_Mode [`COND_MODE`] each; bitm_base (table 6) base items by their Type, the base
/// [`COND_GREATSWORD`] a melee weapon (Type 2) with EquippableSlots 1; apr_base (table 2) appearance 5 in group 0b10, any
/// other in 0b01.
struct CondRows;

/// Fixture: the modal ability every [`CondRows`] row names as its Condition_Mode.
const COND_MODE: i32 = 200;
/// Fixture: bitm_base rows by Type: a melee weapon, a shield, a staff (no melee), a bow.
const COND_SWORD: i32 = 2;
const COND_SHIELD: i32 = 3;
const COND_STAFF: i32 = 5;
const COND_BOW: i32 = 6;
/// Fixture: a two-handed melee weapon (Type 2, EquippableSlots 1).
const COND_GREATSWORD: i32 = 7;

impl crate::world::game::Data for CondRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (1, "Conditions") => Some(row),
            (1, "Condition_AppGroup") => Some(0b10),
            (1, "Condition_Mode") => Some(COND_MODE),
            (2, "AppearanceRestrictionGroup") => Some(if row == 5 { 0b10 } else { 0b01 }),
            (6, "Type") => Some(if row == COND_GREATSWORD { 2 } else { row }),
            (6, "EquippableSlots") => Some(if row == COND_GREATSWORD { 1 } else { 2 }),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A creature holding `main` and `off` (bitm_base rows of [`CondRows`], `None` an empty hand) in its active set, of
/// appearance 5 (the group 0b10), class `class` (property 27), with [`COND_MODE`] switched on.
fn cond_creature(main: Option<i32>, off: Option<i32>, class: i32) -> (World, u32) {
    use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN, SLOT_OFFHAND};
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    for (slot, base) in [(SLOT_MAIN, main), (SLOT_OFFHAND, off)] {
        let Some(base) = base else { continue };
        let i = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        });
        data.owner = c;
        w.get_mut(i).unwrap().item = Some(data);
        w.get_mut(c).unwrap().equipped.insert(slot, i);
    }
    let o = w.get_mut(c).unwrap();
    o.appearance = 5;
    o.properties.insert((27, crate::world::properties::BASE), class as f32);
    o.creature.modal.push(COND_MODE);
    (w, c)
}

/// `use_conditions` of the [`CondRows`] ability whose Conditions are `conditions`, all asked.
fn cond(w: &World, c: u32, conditions: i32) -> (bool, Option<i32>) {
    use_conditions(w, Some(&CondRows), &Default::default(), c, conditions, -1)
}

/// Only Conditions & the asked mask are tested (`AND` at 0x0071C34A); none in both passes with nothing written
/// (0x0071C35A). Ranged with no bow, not asked, passes; asked, it refuses.
#[test]
fn can_use_conditioned_ability_0x0071c310_tests_only_the_asked_conditions() {
    let (w, c) = cond_creature(None, None, 1);
    let asked = |mask: i32| use_conditions(&w, Some(&CondRows), &Default::default(), c, 0x4, mask);
    assert_eq!(asked(0x1), (true, None));
    assert_eq!(asked(0), (true, None));
    assert_eq!(asked(0x4), (false, Some(REASON_RANGED)));
    assert_eq!(cond(&w, c, 0), (true, None), "no Conditions");
}

/// Ranged (0x4) decides the weapons alone (0x0071C3D0..0x0071C3E6): a bow in the main hand passes, though melee, shield,
/// dual and two-handed are asked with it and would fail; a sword, or a bow in the off hand, is refused 222425.
#[test]
fn can_use_conditioned_ability_0x0071c310_ranged_decides_the_weapons_alone() {
    let (w, c) = cond_creature(Some(COND_BOW), None, 1);
    assert_eq!(cond(&w, c, 0x4 | 0x1 | 0x2 | 0x40 | 0x80), (true, None));
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SHIELD), 1);
    assert_eq!(cond(&w, c, 0x4), (false, Some(REASON_RANGED)));
    let (w, c) = cond_creature(None, Some(COND_BOW), 1);
    assert_eq!(cond(&w, c, 0x4), (false, Some(REASON_RANGED)), "the off hand's bow");
}

/// Melee (0x1) passes with a melee weapon in either hand or an empty main hand (0x0071C3FD..0x0071C40F), else 222426.
#[test]
fn can_use_conditioned_ability_0x0071c310_melee_needs_a_melee_weapon_or_an_empty_main_hand() {
    for (main, off, passes) in [
        (Some(COND_SWORD), None, true),
        (Some(COND_STAFF), Some(COND_SWORD), true),
        (None, Some(COND_SHIELD), true),
        (None, None, true),
        (Some(COND_STAFF), None, false),
        (Some(COND_BOW), Some(COND_SHIELD), false),
    ] {
        let (w, c) = cond_creature(main, off, 1);
        let want = if passes {
            (true, None)
        } else {
            (false, Some(REASON_MELEE))
        };
        assert_eq!(cond(&w, c, 0x1), want, "{main:?} {off:?}");
    }
}

/// Shield (0x2) needs a shield in the off hand (0x0071C42E), else 222427; one in the main hand does not count.
#[test]
fn can_use_conditioned_ability_0x0071c310_shield_needs_one_in_the_off_hand() {
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SHIELD), 1);
    assert_eq!(cond(&w, c, 0x2), (true, None));
    let (w, c) = cond_creature(Some(COND_SHIELD), None, 1);
    assert_eq!(cond(&w, c, 0x2), (false, Some(REASON_SHIELD)));
}

/// Dual weapons (0x40) need a melee weapon in each hand (0x0071C447..0x0071C44E), else 315522.
#[test]
fn can_use_conditioned_ability_0x0071c310_dual_needs_a_melee_weapon_in_each_hand() {
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SWORD), 1);
    assert_eq!(cond(&w, c, 0x40), (true, None));
    for (main, off) in [
        (Some(COND_SWORD), None),
        (None, Some(COND_SWORD)),
        (Some(COND_SWORD), Some(COND_SHIELD)),
    ] {
        let (w, c) = cond_creature(main, off, 1);
        assert_eq!(cond(&w, c, 0x40), (false, Some(REASON_DUAL)), "{main:?} {off:?}");
    }
}

/// CanUseConditionedAbility (819) run as a script calls it, with `data` as the game's tables: the whole stack left.
fn call_can_use(w: &mut World, data: &dyn crate::world::game::Data, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: CAN_USE_CONDITIONED_ABILITY,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(data);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// Fixture: [`CondRows`], except that only row 50 has Conditions, the ranged bit; every other row none.
struct OneConditionedRow;

impl crate::world::game::Data for OneConditionedRow {
    fn m2da_int(&self, table: i32, column: &str, row: i32, s: &str) -> Option<i32> {
        match (table, column) {
            (1, "Conditions") => Some(if row == 50 { 0x4 } else { 0 }),
            _ => CondRows.m2da_int(table, column, row, s),
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The handler pops the object, then the ability (handed first to 0x0071C310, 0x0066C266), then the asked mask (second,
/// 0x0066C265): ability 50 asked everything is refused without a bow; the two swapped name row -1, with no Conditions.
#[test]
fn can_use_conditioned_ability_0x0066c1f0_pops_the_ability_then_the_mask() {
    let (mut w, c) = cond_creature(Some(COND_SWORD), None, 1);
    assert_eq!(call_can_use(&mut w, &OneConditionedRow, &[O(c), I(50), I(-1)]), [I(0)]);
    assert_eq!(call_can_use(&mut w, &OneConditionedRow, &[O(c), I(-1), I(50)]), [I(1)]);
}

/// Anything not a creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x0066C24E) answers 0 untested, even for an ability
/// whose conditions a creature would pass.
#[test]
fn can_use_conditioned_ability_0x0066c1f0_answers_0_for_anything_not_a_creature() {
    let (mut w, c) = cond_creature(Some(COND_BOW), None, 1);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0), I(0)]), [I(1)]);
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(p), I(0), I(0)]), [I(0)]);
    assert_eq!(
        call_can_use(&mut w, &CondRows, &[O(OBJECT_INVALID), I(0), I(0)]),
        [I(0)]
    );
}

/// A creature asked no bit its ability's Conditions have passes (0x0071C310 on an empty mask): 1.
#[test]
fn can_use_conditioned_ability_0x0066c1f0_passes_when_no_asked_condition_is_the_abilitys() {
    let (mut w, c) = cond_creature(None, None, 1);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0x4), I(0x1)]), [I(1)]);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0x4), I(0)]), [I(1)]);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0), I(-1)]), [I(1)]);
}

/// A failed asked condition answers 0: ranged asked without a bow; the same creature asked a mask without that bit, 1.
#[test]
fn can_use_conditioned_ability_0x0066c1f0_refuses_a_failed_asked_condition() {
    let (mut w, c) = cond_creature(Some(COND_SWORD), Some(COND_SHIELD), 1);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0x4 | 0x2), I(-1)]), [I(0)]);
    assert_eq!(call_can_use(&mut w, &CondRows, &[O(c), I(0x4 | 0x2), I(0x2)]), [I(1)]);
}

/// The answer is the backend's `== 1` (0x0066C26E..0x0066C275) pushed as one int, 1 or 0, and nothing else.
#[test]
fn can_use_conditioned_ability_0x0066c1f0_pushes_one_int_1_or_0() {
    let (mut w, c) = cond_creature(Some(COND_BOW), None, 1);
    assert_eq!(
        call_can_use(&mut w, &CondRows, &[O(c), I(0x4), I(-1)]),
        vec![Value::Int(1)]
    );
    let (mut w, c) = cond_creature(None, None, 1);
    assert_eq!(
        call_can_use(&mut w, &CondRows, &[O(c), I(0x4), I(-1)]),
        vec![Value::Int(0)]
    );
}

/// Two-handed (0x80) needs a two-handed melee main hand (`IsTwoHanded` 0x00A664C0): then the weapons pass whatever failed
/// before (0x0071C47A), its reason left written; else it fails at once with 378484, over an earlier test's reason.
#[test]
fn can_use_conditioned_ability_0x0071c310_two_handed_passes_or_fails_the_weapons_at_once() {
    let (w, c) = cond_creature(Some(COND_GREATSWORD), None, 1);
    assert_eq!(cond(&w, c, 0x80), (true, None));
    assert_eq!(
        cond(&w, c, 0x2 | 0x80),
        (true, Some(REASON_SHIELD)),
        "shield failed before"
    );
    let (w, c) = cond_creature(Some(COND_SWORD), None, 1);
    assert_eq!(cond(&w, c, 0x80), (false, Some(REASON_TWO_HANDED)), "one-handed");
    let (w, c) = cond_creature(Some(COND_STAFF), None, 1);
    assert_eq!(cond(&w, c, 0x1 | 0x80), (false, Some(REASON_TWO_HANDED)));
}

/// Without ranged or two-handed, the last of melee, shield and dual tested decides (0x0071C4A4): melee and shield give
/// shield's answer, and a fail answers the reason last written.
#[test]
fn can_use_conditioned_ability_0x0071c310_the_last_weapon_test_decides() {
    // A sword, no shield: melee passes, shield fails.
    let (w, c) = cond_creature(Some(COND_SWORD), None, 1);
    assert_eq!(cond(&w, c, 0x1 | 0x2), (false, Some(REASON_SHIELD)));
    // Two swords: shield fails, dual passes.
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SWORD), 1);
    assert_eq!(cond(&w, c, 0x2 | 0x40), (true, Some(REASON_SHIELD)));
    // A sword and a shield: shield passes, dual fails.
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SHIELD), 1);
    assert_eq!(cond(&w, c, 0x2 | 0x40), (false, Some(REASON_DUAL)));
}

/// A failed weapon test's reason stays written when a later one passes (0x0071C41D, never cleared): a staff and a shield
/// fail melee and pass shield, answering TRUE with 222426.
#[test]
fn can_use_conditioned_ability_0x0071c310_a_passed_later_test_keeps_the_written_reason() {
    let (w, c) = cond_creature(Some(COND_STAFF), Some(COND_SHIELD), 1);
    assert_eq!(cond(&w, c, 0x1 | 0x2), (true, Some(REASON_MELEE)));
}

/// Appearance group (0x100): Condition_AppGroup & the appearance row's restriction group (0x0071A210) not 0, else 383166.
#[test]
fn can_use_conditioned_ability_0x0071c310_needs_the_appearance_group() {
    let (mut w, c) = cond_creature(None, None, 1);
    assert_eq!(cond(&w, c, 0x100), (true, None));
    w.get_mut(c).unwrap().appearance = 4;
    assert_eq!(cond(&w, c, 0x100), (false, Some(REASON_APPEARANCE_GROUP)));
}

/// Class (0xE00): a warrior (1) needs 0x800, a mage (2) 0x200, a rogue (3) 0x400, each refused with its own string
/// (0x5D8BF, 0x5D8C0, 0x5D8C1); another class passes any class bit.
#[test]
fn can_use_conditioned_ability_0x0071c310_needs_the_class_bit() {
    for (class, own, reason) in [(1, 0x800, 0x5D8BF), (2, 0x200, 0x5D8C0), (3, 0x400, 0x5D8C1)] {
        let (w, c) = cond_creature(None, None, class);
        assert_eq!(cond(&w, c, own), (true, None), "class {class}");
        assert_eq!(cond(&w, c, 0xE00 & !own), (false, Some(reason)), "class {class}");
    }
    let (w, c) = cond_creature(None, None, 4);
    assert_eq!(cond(&w, c, 0x200), (true, None));
}

/// Mode (0x10): Condition_Mode must be among the active modal abilities (0x0066DD60 at 0x0071C5F2), else 311941.
#[test]
fn can_use_conditioned_ability_0x0071c310_needs_the_mode_on() {
    let (mut w, c) = cond_creature(None, None, 1);
    assert_eq!(cond(&w, c, 0x10), (true, None));
    w.get_mut(c).unwrap().creature.modal.clear();
    assert_eq!(cond(&w, c, 0x10), (false, Some(REASON_MODE)));
}

/// The tests run weapons, group, class, mode, the first to fail answering (0x0071C4B0, 0x0071C51E, 0x0071C5BC): a mage
/// failing all four is refused for its weapon; armed, for its group; then for its class; then for its mode.
#[test]
fn can_use_conditioned_ability_0x0071c310_the_first_failed_test_answers() {
    let all = 0x4 | 0x100 | 0x800 | 0x10;
    let (mut w, c) = cond_creature(None, None, 2);
    w.get_mut(c).unwrap().appearance = 4;
    w.get_mut(c).unwrap().creature.modal.clear();
    assert_eq!(cond(&w, c, all), (false, Some(REASON_RANGED)));
    let (mut w, c) = cond_creature(Some(COND_BOW), None, 2);
    w.get_mut(c).unwrap().appearance = 4;
    w.get_mut(c).unwrap().creature.modal.clear();
    assert_eq!(cond(&w, c, all), (false, Some(REASON_APPEARANCE_GROUP)));
    w.get_mut(c).unwrap().appearance = 5;
    assert_eq!(cond(&w, c, all), (false, Some(0x5D8C0)));
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((27, crate::world::properties::BASE), 1.0);
    assert_eq!(cond(&w, c, all), (false, Some(REASON_MODE)));
    w.get_mut(c).unwrap().creature.modal.push(COND_MODE);
    assert_eq!(cond(&w, c, all), (true, None));
}

/// A creature just made (`CCCreature::InitMembers` 0x006B4070 builds its stats with `CCCreatureStats::CCCreatureStats`
/// 0x0071E940), nothing set on it since.
fn new_stats_creature() -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    (w, c)
}

/// The stats' perception range (+0x68) starts at 0.0 (`FLDZ`, `FSTP` at 0x0071E970..0x0071E976): no range of its own.
#[test]
fn creature_stats_0x0071e940_start_with_no_perception_range() {
    let (w, c) = new_stats_creature();
    assert_eq!(w.get(c).unwrap().creature.perception_range, 0.0);
}

/// The race (+0xB0) starts at 0 (0x0071E9F5..0x0071E9F9): GetCreatureRacialType answers 0 for a creature never given one.
#[test]
fn creature_stats_0x0071e940_start_with_race_0() {
    let (mut w, c) = new_stats_creature();
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(0)]);
}

/// The four ability vectors (+0x150..+0x180, `__ehvec_ctor` at 0x0071EA6D) start empty: no ability is held.
#[test]
fn creature_stats_0x0071e940_start_with_no_abilities() {
    let (mut w, c) = new_stats_creature();
    assert!(w.get(c).unwrap().abilities.is_empty());
    assert_eq!(call(&mut w, c, HAS_ABILITY, &[O(c), I(100)]), [I(0)]);
}

/// The active modal abilities (+0xF8, the vector made at 0x0071EA3D) start empty.
#[test]
fn creature_stats_0x0071e940_start_with_no_active_modes() {
    let (w, c) = new_stats_creature();
    assert!(w.get(c).unwrap().creature.modal.is_empty());
}

/// The cooldowns (+0xF4 = 0 at 0x0071EA37) start with none.
#[test]
fn creature_stats_0x0071e940_start_with_no_cooldowns() {
    let (w, c) = new_stats_creature();
    assert!(w.get(c).unwrap().creature.cooldowns.is_empty());
}

/// The properties are freshly made (`CreatureProperties::CreatureProperties` 0x00796AD0 at 0x0071EA7D): nothing stored, so
/// each reads its default, as one set and cleared again would not.
#[test]
fn creature_stats_0x0071e940_start_with_default_properties() {
    use crate::world::properties::BASE;
    let (w, c) = new_stats_creature();
    assert!(w.get(c).unwrap().properties.is_empty());
    let (mut w2, d) = new_stats_creature();
    assert_eq!(
        crate::world::properties::property(&w, c, HEALTH, BASE),
        crate::world::properties::property(&w2, d, HEALTH, BASE)
    );
    call(&mut w2, d, SET_CREATURE_PROPERTY, &[O(d), I(HEALTH), F(40.0), I(BASE)]);
    assert_ne!(
        crate::world::properties::property(&w, c, HEALTH, BASE),
        crate::world::properties::property(&w2, d, HEALTH, BASE)
    );
}

/// The party data (+0x1B4 = 0 at 0x0071EA89) starts null: no quickbars until the creature enters the pool.
#[test]
fn creature_stats_0x0071e940_start_with_no_party_data() {
    let (w, c) = new_stats_creature();
    assert!(!w.interface.quickbars.contains_key(&c));
}

/// The weapon condition the passives were applied for (+0x1B8) starts at 0xFF, none (0x0071EA8F): `None` stands for it.
#[test]
fn creature_stats_0x0071e940_start_with_the_passives_for_no_condition() {
    let (w, c) = new_stats_creature();
    assert_eq!(w.get(c).unwrap().creature.passive_condition, None);
}

/// The quickbar cursor (+0x1BC) starts at 0 (0x0071EA99): no entry, which answers 0.
#[test]
fn creature_stats_0x0071e940_start_with_the_quickbar_cursor_at_0() {
    let (w, c) = new_stats_creature();
    assert_eq!(w.interface.quickbar_cursor.get(&c).copied().unwrap_or(0), 0);
}

/// Fixture: cla_data (table 3) whose class 2 alone has BUsesMana.
struct ManaClasses;

impl crate::world::game::Data for ManaClasses {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 3 && column == "BUsesMana").then_some(i32::from(row == 2))
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// Uses-mana (+0x6C) starts false (0x0071E9B6) until a class is set (`SetClass` 0x0071B070 into 0x0071A070): a new
/// creature's class does not use mana; given the mana class it does.
#[test]
fn creature_stats_0x0071e940_start_without_mana() {
    use crate::world::properties::BASE;
    let (mut w, c) = new_stats_creature();
    let class = |w: &World| crate::world::properties::property(w, c, 27, BASE) as i32;
    assert!(!crate::game::combat::ability::uses_mana(Some(&ManaClasses), class(&w)));
    call(&mut w, c, SET_CREATURE_PROPERTY, &[O(c), I(27), F(2.0), I(BASE)]);
    assert!(crate::game::combat::ability::uses_mana(Some(&ManaClasses), class(&w)));
}

/// Every asked test passing answers TRUE (0x0071C34E, 0x0071C609), nothing written.
#[test]
fn can_use_conditioned_ability_0x0071c310_passes_when_every_test_does() {
    let (w, c) = cond_creature(Some(COND_SWORD), Some(COND_SHIELD), 1);
    assert_eq!(cond(&w, c, 0x1 | 0x2 | 0x100 | 0x800 | 0x10), (true, None));
}

/// A creature's data with `ability`'s cooldown under `tag`, ending at 5 on the world's clock, set for 4 seconds.
fn cooling_data(ability: i32, tag: &str) -> CreatureData {
    let mut c = CreatureData::default();
    c.cooldowns.insert(
        (ability, tag.to_string()),
        Cooldown {
            end: 5.0,
            duration: 4.0,
        },
    );
    c
}

/// `Find` (0x0071C250) finding no entry answers 0 (`FLDZ` at 0x0071CE85).
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_answers_0_without_an_entry() {
    let c = CreatureData::default();
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 1.0), 0.0);
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "ring", 1.0), 0.0);
}

/// The entry found answers its remaining time (+0x24, read at 0x0071CE7A).
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_answers_the_entry_s_remaining_time() {
    let c = cooling_data(10, "");
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 1.0), 4.0);
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 3.5), 1.5);
}

/// The ability is matched exactly (`CMP [ESI], ECX` at 0x0071C288): another ability under the tag is not found.
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_matches_the_ability_exactly() {
    let c = cooling_data(10, "");
    assert_eq!(for_script_get_remaining_cooldown(&c, 11, "", 1.0), 0.0);
}

/// The tag is matched without case (`EqualsNoCase` 0x004C0A50, called at 0x0071C292).
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_matches_the_tag_without_case() {
    let c = cooling_data(10, "ring");
    for tag in ["ring", "RING", "Ring"] {
        assert_eq!(for_script_get_remaining_cooldown(&c, 10, tag, 1.0), 4.0, "{tag}");
    }
}

/// An entry under another tag is another entry: a cooldown under "ring" leaves the empty tag and "amulet" at 0.
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_another_tag_is_another_entry() {
    let c = cooling_data(10, "ring");
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 1.0), 0.0);
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "amulet", 1.0), 0.0);
}

/// A run-out entry answers 0, not a time below it (the tick's floor, 0x0071C88A).
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_a_run_out_entry_answers_0() {
    let c = cooling_data(10, "");
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 5.0), 0.0);
    assert_eq!(for_script_get_remaining_cooldown(&c, 10, "", 9.0), 0.0);
}

/// The script command (0x0066A280, calling 0x0071CE60) answers what the function does, the tag without case.
#[test]
fn for_script_get_remaining_cooldown_0x0071ce60_is_the_script_command_s_answer() {
    let (mut w, c) = new_stats_creature();
    w.now = 1.0;
    w.get_mut(c).unwrap().creature = cooling_data(10, "ring");
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("RING")]),
        [F(4.0)]
    );
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("")]), [F(0.0)]);
}

/// GetRemainingCooldown (0x0066A280) pops the object (0x0066A2C1), the ability (0x0066A2DD), then the tag (0x0066A309),
/// and leaves one float alone on the stack (0x0066A36E).
#[test]
fn get_remaining_cooldown_0x0066a280_pops_object_ability_tag_and_pushes_one_float() {
    let (mut w, c) = new_stats_creature();
    w.now = 2.0;
    w.get_mut(c).unwrap().creature = cooling_data(10, "ring");
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("ring")]),
        [F(3.0)]
    );
}

/// With 2 arguments no tag is popped (`CMP argc,3 / JL` at 0x0066A2FC): the empty tag's entry answers.
#[test]
fn get_remaining_cooldown_0x0066a280_with_two_arguments_asks_the_empty_tag() {
    let (mut w, c) = new_stats_creature();
    w.now = 1.0;
    w.get_mut(c).unwrap().creature = cooling_data(10, "");
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10)]), [F(4.0)]);
    w.get_mut(c).unwrap().creature = cooling_data(10, "ring");
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10)]), [F(0.0)]);
}

/// A creature answers the backend's (0x0071CE60, called at 0x0066A357) remaining time, the tag without case.
#[test]
fn get_remaining_cooldown_0x0066a280_answers_the_creature_s_remaining_time() {
    let (mut w, c) = new_stats_creature();
    w.now = 1.0;
    w.get_mut(c).unwrap().creature = cooling_data(10, "ring");
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("Ring")]),
        [F(4.0)]
    );
}

/// No entry under the ability and tag answers 0.0 (0x0071CE85): another tag or another ability is not it.
#[test]
fn get_remaining_cooldown_0x0066a280_answers_0_without_the_entry() {
    let (mut w, c) = new_stats_creature();
    w.now = 1.0;
    w.get_mut(c).unwrap().creature = cooling_data(10, "ring");
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(10), s("amulet")]),
        [F(0.0)]
    );
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(c), I(11), s("ring")]),
        [F(0.0)]
    );
}

/// Anything not a creature (`GetCreatureById` null, `JZ` at 0x0066A33E), and no object, keeps the 0.0 (0x0066A32A): the
/// backend is not asked, whatever the object holds.
#[test]
fn get_remaining_cooldown_0x0066a280_answers_0_for_a_non_creature() {
    let (mut w, c) = new_stats_creature();
    w.now = 1.0;
    let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    w.get_mut(p).unwrap().creature = cooling_data(10, "");
    let s = |t: &str| Value::String(Arc::from(t));
    assert_eq!(call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(p), I(10), s("")]), [F(0.0)]);
    assert_eq!(
        call(&mut w, c, GET_REMAINING_COOLDOWN, &[O(OBJECT_INVALID), I(10), s("")]),
        [F(0.0)]
    );
}

/// `ScriptBackend::ForScript_IsObjectHostile` (0x0064BB40): both ids resolved by `GetCreatureById` (0x005D58C0, a
/// creature only), then `IsCreatureHostile` (0x0064B900), as [`crate::game::combat::hostile_to`] answers it.
mod for_script_is_object_hostile_tests {
    use crate::game::combat::hostile_to;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{RESET_REACTION, SET_REACTION_OVERRIDE};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn set_override(w: &mut World, c: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_REACTION_OVERRIDE, &[Value::Object(c), Value::Int(v)]);
    }

    /// `GetCreatureById` answers null for an id not held or an object whose type byte is not 6 (0x005D58C0), and
    /// `IsCreatureHostile` answers 0 for a null on either side (0x0064B90C, 0x0064B914), even against a hostile group.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_is_false_unless_both_are_creatures() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("group", 6);
        set_override(&mut w, a, 1);
        let module = w.module();
        for other in [p, area, module, OBJECT_INVALID, 0x7777] {
            assert!(!hostile_to(&w, a, other), "{other:#x}");
            assert!(!hostile_to(&w, other, a), "{other:#x}");
        }
    }

    /// One group: `CMP ESI, EDI` at 0x0064B948 skips the override branch, and the table holds no group hostile to itself.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_is_false_within_one_group() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 5, Vec3::ZERO);
        assert!(!hostile_to(&w, a, b));
        set_override(&mut w, a, 1);
        set_override(&mut w, b, 1);
        assert!(
            !hostile_to(&w, a, b),
            "one group goes to the table (0x0064B94A), whose row holds no group hostile to itself"
        );
    }

    /// 0x0064B938..0x0064B95F: different groups and either side overridden (+0x3B8 == 1): hostile only where either's
    /// value (+0x3BC) is 1, whatever the groups' table says.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_lets_either_override_decide_between_groups() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let friend = creature(&mut w, area, 7, Vec3::ZERO);
        set_override(&mut w, b, 0);
        assert!(!hostile_to(&w, a, b), "an override of 0 beats hostile groups");
        set_override(&mut w, a, 1);
        assert!(hostile_to(&w, a, b), "either side's 1");
        assert!(hostile_to(&w, a, friend), "a 1 against a friendly group");
        assert!(hostile_to(&w, friend, a), "the override on the second side");
        set_override(&mut w, a, 2);
        assert!(!hostile_to(&w, a, friend), "only 1 exactly is hostile");
    }

    /// 0x0064B966..0x0064B980: no override on either side, the higher group's row asked of the lower; a reset override
    /// (ResetReaction) gives the table back.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_reads_the_groups_table_without_overrides() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        assert!(!hostile_to(&w, a, b));
        w.set_hostile(5, 6, true);
        assert!(hostile_to(&w, a, b));
        set_override(&mut w, b, 0);
        assert!(!hostile_to(&w, a, b));
        let hero = w.hero();
        call(&mut w, hero, RESET_REACTION, &[Value::Object(b)]);
        assert!(hostile_to(&w, a, b), "the table again once the override is reset");
        w.set_hostile(6, 5, false);
        assert!(
            !hostile_to(&w, a, b),
            "the pair is one entry whichever group is named first"
        );
    }

    /// The groups are sorted before the lookup (0x0064B922..0x0064B930) and the override tests are symmetric: either
    /// order of the two ids gives one answer.
    #[test]
    fn for_script_is_object_hostile_0x0064bb40_answers_the_same_either_way_round() {
        let (mut w, area) = world();
        w.set_hostile(3, 9, true);
        let a = creature(&mut w, area, 9, Vec3::ZERO);
        let b = creature(&mut w, area, 3, Vec3::ZERO);
        let c = creature(&mut w, area, 4, Vec3::ZERO);
        set_override(&mut w, c, 1);
        for (x, y) in [(a, b), (a, c), (b, c)] {
            assert_eq!(hostile_to(&w, x, y), hostile_to(&w, y, x), "{x} {y}");
        }
        assert!(hostile_to(&w, a, b));
        assert!(hostile_to(&w, b, a));
    }
}

/// A creature with a sword in hand in set 0 and another stored in set 1: (world, creature, first, second).
fn two_sets() -> (World, u32, u32, u32) {
    use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN};
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = |w: &mut World| {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 2,
            stack: 1,
            ability: -1,
            ..ItemTemplate::default()
        });
        // No item ability (200000, the shipped items' none).
        data.ability = 200_000;
        w.get_mut(id).unwrap().item = Some(data);
        id
    };
    let (first, second) = (sword(&mut w), sword(&mut w));
    {
        let mut f = Functions::new(&mut w);
        assert!(f.equip(c, first, SLOT_MAIN, -1));
        assert!(f.equip(c, second, SLOT_MAIN, 1));
    }
    (w, c, first, second)
}

/// The active set (`crate::world::state::object::WEAPON_SET`, 0 when unset) and what the main hand holds.
fn active_and_hand(w: &World, c: u32) -> (i32, Option<u32>) {
    let o = w.get(c).unwrap();
    (
        o.state
            .get(crate::world::state::object::WEAPON_SET)
            .copied()
            .unwrap_or(0),
        o.equipped.get(&crate::game::items::SLOT_MAIN).copied(),
    )
}

/// `ScriptCommand::SWITCHWEAPONSET` (0x0065CCC0) pops the object (0x0065CCCD) and then the set (0x0065CCEC): the creature
/// given first and 1 after it switch to set 1. In the other order the object pop fails and the script aborts, and nothing
/// is switched.
#[test]
fn switch_weapon_set_0x0065ccc0_pops_the_object_then_the_set() {
    let (mut w, c, first, second) = two_sets();
    assert!(aborts(&mut w, SWITCH_WEAPON_SET, &[I(1), O(c)]));
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
}

/// A set below the count is switched to (`ForScript_SwitchWeaponSet` 0x006A8FA0, `SwitchToSet` at 0x006A8FE4): the hand
/// takes the new set's weapon and the old one is stored in its set; 0 switches back.
#[test]
fn switch_weapon_set_0x0065ccc0_switches_a_creature_to_the_set_asked() {
    let (mut w, c, first, second) = two_sets();
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
    assert_eq!(
        w.get(c).unwrap().weapon_sets.get(&(0, crate::game::items::SLOT_MAIN)),
        Some(&first)
    );
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(0)]);
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}

/// -1 is the set after the active one, wrapping from the last back to 0 ((active + 1) % GetSetCount, 0x006A8FBB-0x006A8FD4).
#[test]
fn switch_weapon_set_0x0065ccc0_minus_one_is_the_next_set_wrapping() {
    let (mut w, c, first, second) = two_sets();
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
    assert_eq!(active_and_hand(&w, c), (1, Some(second)));
    call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}

/// A set not below the count, or a negative one other than -1, changes nothing (compared unsigned, the JNC at 0x006A8FDF).
#[test]
fn switch_weapon_set_0x0065ccc0_a_set_out_of_range_changes_nothing() {
    for set in [2, 7, -5, i32::MIN] {
        let (mut w, c, first, second) = two_sets();
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(set)]);
        assert_eq!(active_and_hand(&w, c), (0, Some(first)), "set {set}");
        assert_eq!(
            w.get(c).unwrap().weapon_sets.get(&(1, crate::game::items::SLOT_MAIN)),
            Some(&second),
            "set {set}"
        );
    }
}

/// An object `GetCreatureById` (0x005D58C0 at 0x0065CCFF) does not find is skipped (the JZ at 0x0065CD06): a placeable is
/// given no weapon set, and no object goes on with nothing changed.
#[test]
fn switch_weapon_set_0x0065ccc0_skips_an_object_not_a_creature() {
    let (mut w, c, first, _) = two_sets();
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
    for set in [1, -1] {
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(p), I(set)]);
        assert!(
            !w.get(p)
                .unwrap()
                .state
                .contains_key(crate::world::state::object::WEAPON_SET),
            "set {set}"
        );
    }
    assert!(!aborts(&mut w, SWITCH_WEAPON_SET, &[O(OBJECT_INVALID), I(1)]));
    assert_eq!(active_and_hand(&w, c), (0, Some(first)));
}

/// The handler answers 0 with nothing pushed (0x0065CD14), switched or not, for a creature, another object or none.
#[test]
fn switch_weapon_set_0x0065ccc0_pushes_nothing() {
    let (mut w, c, ..) = two_sets();
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
    for (o, set) in [(c, 1), (c, 5), (p, 0), (OBJECT_INVALID, 0)] {
        assert!(
            call(&mut w, c, SWITCH_WEAPON_SET, &[O(o), I(set)]).is_empty(),
            "{o} {set}"
        );
    }
}

/// Fixture: apr_base rows by their ModelType for SetAppearanceType's kind test: a humanoid (mask 15 as a first model, kind 8),
/// another humanoid, a bear (mask 1, kind 1) and a row of a kind no humanoid model takes (16).
const APR_HUMANOID: i32 = 3;
const APR_OTHER_HUMANOID: i32 = 4;
const APR_BEAR: i32 = 50;
const APR_UNFIT: i32 = 60;

/// The animation base's kind mask (+0x10) by the first row against `GetModelKind` (0x007490D0) of the new one; a first row of
/// no kind (0) has no base and no test (`AnimBase::Create` 0x00A61770).
struct ModelKinds;

impl crate::world::game::Data for ModelKinds {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        let mask = |row| match row {
            0 => 0,
            APR_BEAR => 1,
            _ => 15,
        };
        let kind = |row| match row {
            APR_BEAR => 1,
            APR_UNFIT => 16,
            _ => 8,
        };
        (mask(first) != 0).then(|| kind(new) & mask(first) != 0)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// SetAppearanceType(object, row, bSetAsOriginal) with the kinds above; what it left on the stack.
fn set_appearance_type(w: &mut World, object: u32, row: i32, as_original: i32) -> Vec<Value> {
    let ops = vec![
        Op::Const(I(as_original)),
        Op::Const(I(row)),
        Op::Const(O(object)),
        Op::Action {
            command: SET_APPEARANCE_TYPE,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = object;
    let mut f = Functions::new(w);
    f.data = Some(&ModelKinds);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// A creature first made with `row`.
fn creature_of_row(w: &mut World, row: i32) -> u32 {
    let c = creature(w);
    w.get_mut(c).unwrap().appearance = row;
    c
}

fn row_of(w: &World, c: u32) -> i32 {
    w.get(c).unwrap().appearance
}

/// 0x00674D05 to 0x00674D0F: only -1 or a row above 0 goes on; 0 and -2 change neither the row nor, with bSetAsOriginal, the
/// original.
#[test]
fn set_appearance_type_0x00674c80_ignores_a_row_of_zero_or_below_but_minus_one() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    for row in [0, -2] {
        set_appearance_type(&mut w, c, row, 1);
        assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID, "{row}");
    }
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
}

/// GetCreatureById (0x005D58C0 at 0x00674D20): anything not a creature is left as it is, nothing pushed, the script going on.
#[test]
fn set_appearance_type_0x00674c80_skips_an_object_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().appearance = 3;
    assert!(set_appearance_type(&mut w, p, 5, 1).is_empty());
    assert_eq!(row_of(&w, p), 3);
    assert!(set_appearance_type(&mut w, OBJECT_INVALID, 5, 0).is_empty());
    assert!(set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0).is_empty());
}

/// SetOriginalType (0x00747B40 at 0x00674D4E): a row with bSetAsOriginal is the original a later -1 goes back to.
#[test]
fn set_appearance_type_0x00674c80_a_row_set_as_original_is_where_minus_one_returns() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 1);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// SetOriginalType (0x00674D4E) comes before the row's compare (0x00674D57): the row the creature has, set as original,
/// changes nothing else but becomes the original.
#[test]
fn set_appearance_type_0x00674c80_the_same_row_set_as_original_is_kept_as_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 1);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// SetOriginalType (0x00674D4E) comes before the model's kind test (0x00674E02): a row the model refuses is not taken, but
/// with bSetAsOriginal it is the original all the same.
#[test]
fn set_appearance_type_0x00674c80_a_refused_row_set_as_original_is_still_the_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_UNFIT, 1);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(w.get(c).unwrap().creature.original_appearance, Some(APR_UNFIT));
}

/// 0x00674D57: the row the creature has already returns before SetAppearance (0x006C1400), whose LOD class 1 is not given.
#[test]
fn set_appearance_type_0x00674c80_the_row_it_has_changes_nothing() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.get(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY
    );
}

/// The compare (MOVZX/CMP word at 0x00674D57) and SizeFromAprBase (0x00748A40) take the low 16 bits: 65536 + r is row r, and
/// 65536 + the row it has is the same row.
#[test]
fn set_appearance_type_0x00674c80_takes_the_low_16_bits_of_the_row() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, 65536 + APR_OTHER_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, 65536 + APR_OTHER_HUMANOID, 0);
    assert_eq!(
        w.get(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY
    );
}

/// -1 (0x00674D9A): the copy takes the original row (+0x5A), the row the creature was made with where none was set.
#[test]
fn set_appearance_type_0x00674c80_minus_one_goes_back_to_the_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    assert_eq!(row_of(&w, c), APR_BEAR);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
}

/// 0x00674DF6 to 0x00674E04: a row whose kind does not overlap the first model's mask is refused, the row kept.
#[test]
fn set_appearance_type_0x00674c80_a_row_the_first_model_cannot_take_is_refused() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_UNFIT, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.get(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY,
        "no SetAppearance"
    );
}

/// The mask is the first model's (+0x10, the constructors alone write it): a humanoid that became a bear can take a
/// humanoid's row again, which a bear's mask would refuse.
#[test]
fn set_appearance_type_0x00674c80_tests_against_the_first_models_kinds() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// 0x00674DEB: a creature whose first row has no kind has no animation base, so no test: any row is taken.
#[test]
fn set_appearance_type_0x00674c80_a_creature_with_no_base_takes_any_row() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, 0);
    set_appearance_type(&mut w, c, APR_UNFIT, 0);
    assert_eq!(row_of(&w, c), APR_UNFIT);
}

/// A row taken goes through SetAppearance (0x006C1400 at 0x00674E1B), which files the creature under LOD class 1; -1 with the
/// original already the row is no 0xFFFF row (0x00674D57), so it reaches SetAppearance too, unchanged.
#[test]
fn set_appearance_type_0x00674c80_a_taken_row_and_minus_one_call_set_appearance() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    assert_eq!(
        w.get(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_LEFT
    );
    set_appearance_type(&mut w, c, -1, 0);
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.get(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_LEFT
    );
}

/// GetPerceivedCreatureList's answer: the object array it pushed.
fn perceived_list(w: &mut World, caller: u32, o: u32, filter: i32) -> Vec<Value> {
    match &call(w, caller, GET_PERCEIVED_CREATURE_LIST, &[O(o), I(filter)])[..] {
        [Value::Array(OBJECTS, ids)] => ids.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// GetPerceivedCreatureList (0x00670D40) pops the object (0x00670D6F), then the filter (0x00670D9B), and pushes one object
/// array (0x00670E46) over the cell beneath, returning normally; no object's answer is an array too.
#[test]
fn get_perceived_creature_list_0x00670d40_pops_object_then_filter_and_pushes_one_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let seen = w.add(ObjectType::Creature, "s", "s", area, Vec3::new(2.0, 0.0, 0.0));
    w.get_mut(c).unwrap().creature.perceived = vec![seen];
    for (o, ids) in [(c, vec![O(seen)]), (OBJECT_INVALID, vec![])] {
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(I(0)),
            Op::Const(O(o)),
            Op::Action {
                command: GET_PERCEIVED_CREATURE_LIST,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(7), Value::array(OBJECTS, ids)]);
    }
}

/// The object is asked for its creature (slot +0x10, the `JZ` at 0x00670DD8): a placeable, whatever its data holds, and no
/// object at all (GetObjectById null, 0x00670DCB) answer the empty vector made at 0x00670DAA.
#[test]
fn get_perceived_creature_list_0x00670d40_is_empty_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().creature.perceived = vec![c];
    assert_eq!(perceived_list(&mut w, c, p, 0), []);
    assert_eq!(perceived_list(&mut w, c, OBJECT_INVALID, 0), []);
    assert_eq!(perceived_list(&mut w, c, 0x7777, 0), []);
}

/// Filter 0: every id of the creature's perceived set (+0xC18), in the std::set's ascending order (0x006B3330), whatever
/// order they were perceived in, hostile or not.
#[test]
fn get_perceived_creature_list_0x00670d40_filter_0_answers_the_whole_set_ascending() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::new(2.0, 0.0, 0.0));
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(3.0, 0.0, 0.0));
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::new(4.0, 0.0, 0.0));
    w.get_mut(b).unwrap().state.insert("group", 1);
    let mut ids = [a, b, d];
    ids.sort_unstable();
    w.get_mut(c).unwrap().creature.perceived = vec![ids[2], ids[0], ids[1]];
    assert_eq!(perceived_list(&mut w, c, c, 0), ids.map(O));
}

/// Filter 1: only the ids the popped creature is hostile to (`CCCreature::IsHostileTo` 0x006B33AC), ascending; the
/// hostility is the popped creature's, not the calling script's owner's.
#[test]
fn get_perceived_creature_list_0x00670d40_filter_1_answers_the_hostile_of_the_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let friend = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(2.0, 0.0, 0.0));
    w.get_mut(friend).unwrap().state.insert("group", 0);
    let foe1 = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    let foe2 = w.add(ObjectType::Creature, "y", "y", area, Vec3::new(4.0, 0.0, 0.0));
    for f in [foe1, foe2] {
        w.get_mut(f).unwrap().state.insert("group", 1);
    }
    w.get_mut(c).unwrap().creature.perceived = vec![foe2, friend, foe1];
    let mut foes = [foe1, foe2];
    foes.sort_unstable();
    // The caller is a foe itself: hostile to `c` and to the friend, not to the other foe.
    assert_eq!(perceived_list(&mut w, foe1, c, 1), foes.map(O));
    // A foe made not hostile by its override drops out.
    call(&mut w, c, SET_REACTION_OVERRIDE, &[O(foe2), I(0)]);
    assert_eq!(perceived_list(&mut w, c, c, 1), [O(foe1)]);
}

/// Any filter other than 0 or 1 pushes nothing (the test at 0x006B33C4): an empty array, though the set has a hostile.
#[test]
fn get_perceived_creature_list_0x00670d40_other_filters_answer_an_empty_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    w.get_mut(foe).unwrap().state.insert("group", 1);
    w.get_mut(c).unwrap().creature.perceived = vec![foe];
    for filter in [2, -1, 100] {
        assert_eq!(perceived_list(&mut w, c, c, filter), [], "filter {filter}");
    }
}

/// Each id of the set is pushed with no lookup of its object (push_back at 0x006B33CD): an id the world does not have is
/// answered with filter 0, in its ascending place.
#[test]
fn get_perceived_creature_list_0x00670d40_answers_an_id_the_world_no_longer_has() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let seen = w.add(ObjectType::Creature, "s", "s", area, Vec3::new(2.0, 0.0, 0.0));
    let gone = 0x7777;
    assert!(w.get(gone).is_none() && seen < gone, "fixture");
    w.get_mut(c).unwrap().creature.perceived = vec![gone, seen];
    assert_eq!(perceived_list(&mut w, c, c, 0), [O(seen), O(gone)]);
}

/// A creature whose perceived set is empty answers an empty array whatever the filter: the walk's first test (0x006B33A3)
/// leaves the loop before anything is pushed.
#[test]
fn get_perceived_creature_list_0x006b3330_an_empty_set_answers_an_empty_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "x", "x", area, Vec3::new(3.0, 0.0, 0.0));
    w.get_mut(foe).unwrap().state.insert("group", 1);
    assert!(w.get(c).unwrap().creature.perceived.is_empty(), "fixture");
    for filter in [0, 1] {
        assert_eq!(perceived_list(&mut w, c, c, filter), [], "filter {filter}");
    }
}

/// ClearThreatTable (0x00673030) pops one object (0x00673043) and pushes nothing (0x00673078): the cell beneath is all that
/// is left, a creature's call and no object's alike.
#[test]
fn clear_threat_table_0x00673030_pops_one_object_and_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().creature.threat = vec![(c, 1.0, 0.0)];
    for o in [c, OBJECT_INVALID] {
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(O(o)),
            Op::Action {
                command: CLEAR_THREAT_TABLE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [I(7)]);
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for is skipped (the `JZ` at 0x00673066): a placeable keeps
/// what its data holds, and no object clears nothing.
#[test]
fn clear_threat_table_0x00673030_leaves_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().creature.threat = vec![(c, 2.0, 1.0)];
    w.get_mut(c).unwrap().creature.threat = vec![(p, 3.0, 0.0)];
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(p)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(OBJECT_INVALID)]);
    assert_eq!(w.get(p).unwrap().creature.threat, [(c, 2.0, 1.0)]);
    assert_eq!(w.get(c).unwrap().creature.threat, [(p, 3.0, 0.0)]);
}

/// Only the popped creature's table (its +0xC60, 0x00673068) is resized: the calling script's owner and another creature
/// keep theirs.
#[test]
fn clear_threat_table_0x00673030_clears_only_the_popped_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(a), O(c), F(4.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(b), O(c), F(3.0)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(a)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(a)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(5.0)]);
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(b), O(c)]), [F(3.0)]);
}

/// GetAbilityList (0x00673080) pops the object (0x006730B8), then the type (0x006730ED), then the cooldown flag
/// (0x00673109), and pushes one int array (0x00673203) over the cell beneath. The type and flag are handed on in that
/// order (0x00673146-0x0067314F): type 1 with no filter lists both talents, type 0 with the filter only the one cooling.
#[test]
fn get_ability_list_0x00673080_pops_object_type_then_flag_and_pushes_one_array() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 11, 20]);
    cool(&mut w, c, 11, 5.0, "");
    for (kind, cooling, found) in [(1, 0, vec![I(10), I(11)]), (0, 1, vec![I(11)])] {
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(I(cooling)),
            Op::Const(I(kind)),
            Op::Const(O(c)),
            Op::Action {
                command: GET_ABILITY_LIST,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = Functions::new(&mut w);
        f.data = Some(&AbilityTypes);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(
            machine.stack(),
            [I(7), Value::array(INTS, found)],
            "type {kind}, filter {cooling}"
        );
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers the empty int array (the `JZ` at 0x00673139): a
/// placeable holding abilities, no object, an id the world does not have.
#[test]
fn get_ability_list_0x00673080_is_empty_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10]);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().abilities.extend([10, 20]);
    w.interface.quickbars.insert(p, Default::default());
    for o in [p, OBJECT_INVALID, 0x7777] {
        assert_eq!(ability_list(&mut w, o, 0, 0), Vec::<i32>::new(), "object {o}");
    }
}

/// A creature whose GetStats (0x0069FE20) answers none, its party data (stats+0x1B4) 0, answers the empty int array (the
/// `JZ` at 0x00673144), any type and flag; given the data, the same creature lists its abilities.
#[test]
fn get_ability_list_0x00673080_is_empty_without_party_data() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 20]);
    cool(&mut w, c, 10, 5.0, "");
    w.interface.quickbars.remove(&c);
    for (kind, cooling) in [(0, 0), (1, 0), (0, 1)] {
        assert_eq!(ability_list(&mut w, c, kind, cooling), Vec::<i32>::new());
    }
    w.interface.quickbars.insert(c, Default::default());
    assert_eq!(ability_list(&mut w, c, 0, 0), [10, 20]);
}

/// The flag is handed on as popped and tested for non-zero (the callee's `param_4 != 0`): any non-zero value filters, as 1.
#[test]
fn get_ability_list_0x00673080_any_nonzero_flag_filters() {
    let mut w = World::default();
    let c = ability_holder(&mut w, &[10, 11]);
    cool(&mut w, c, 11, 5.0, "");
    for cooling in [1, 2, -1] {
        assert_eq!(ability_list(&mut w, c, 1, cooling), [11], "flag {cooling}");
    }
    assert_eq!(ability_list(&mut w, c, 1, 0), [10, 11]);
}

/// A body bag in the creature's area, flagged as one (+0x600) and linked to it (+0x664), as `ForScript_SpawnBodyBag` leaves it.
fn add_body_bag_of(w: &mut World, c: u32) -> u32 {
    let area = w.get(c).unwrap().area;
    let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    w.get_mut(bag).unwrap().state.insert("body_bag_of", c as i32);
    crate::world::objects::placeables::set_is_body_bag(w, bag, 1);
    bag
}

/// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x2BA: a body bag (a placeable, +0x600 set) whose creature
/// (+0x664) is found has that creature's decay delay set (`SetDecayDelay` 0x0069F360 at 0x0066C153).
#[test]
fn set_object_property_0x0066be50_bodybag_decay_delay_sets_the_bags_creatures_delay() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = add_body_bag_of(&mut w, c);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_BODYBAG_DECAY_DELAY,
        &[O(bag), I(500)],
    );
    assert!(w.get(c).unwrap().creature.decay.delay_set);
}

/// Case 0x2BA is a placeable's alone (slot 0x24 at 0x0066C11F): a creature given directly is not a bag, and its own cases do
/// not take 0x2BA, so its delay is not set.
#[test]
fn set_object_property_0x0066be50_bodybag_decay_delay_on_a_creature_does_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_BODYBAG_DECAY_DELAY,
        &[O(c), I(500)],
    );
    assert!(!w.get(c).unwrap().creature.decay.delay_set);
}

/// A placeable whose body-bag flag (+0x600) is clear (`JZ` at 0x0066C134) sets nothing, though it still names a creature.
#[test]
fn set_object_property_0x0066be50_bodybag_decay_delay_needs_the_body_bag_flag() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = add_body_bag_of(&mut w, c);
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_BODYBAG_DECAY_DELAY,
        &[O(bag), I(500)],
    );
    assert!(!w.get(c).unwrap().creature.decay.delay_set);
}

/// ClearCreatureProperties (case 0x14D) is a creature's alone: a placeable's properties are left as they are.
#[test]
fn set_object_property_0x0066be50_clear_creature_properties_leaves_a_placeable() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().properties.insert((11, 1), 4.0);
    call(&mut w, c, CLEAR_CREATURE_PROPERTIES, &[O(p)]);
    assert_eq!(w.get(p).unwrap().properties.get(&(11, 1)), Some(&4.0));
}

/// The valid innate effects of type 2 on an object: the interactive marker.
fn interactive_markers(w: &World, o: u32) -> usize {
    let listed = &w.get(o).unwrap().effects;
    listed
        .iter()
        .filter(|e| {
            e.kind == INTERACTIVE_EFFECT_TYPE && e.duration_type == crate::game::effects::DURATION_INNATE && !e.invalid
        })
        .count()
}

/// `CCCreature::ForScript_SpawnBodyBag` (0x006A91E0) with a bag made or found calls `CCObject::AddInteractiveEffect` on the
/// creature (0x006A92F2): a dead, interactive creature with something to loot (its slot 0x94,
/// `CCCreature::ShouldShowInteractiveEffect` 0x006BA840) carries the interactive marker after SpawnBodyBag, once however
/// often it is spawned; a living one spawned by force carries none.
#[test]
fn for_script_spawn_body_bag_0x006a91e0_gives_the_lootable_corpse_the_interactive_marker() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    item(&mut w, c, true);
    assert_eq!(interactive_markers(&w, c), 0);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(interactive_markers(&w, c), 1);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(interactive_markers(&w, c), 1, "one already held: none added");
    let living = creature(&mut w);
    item(&mut w, living, true);
    call(&mut w, living, SPAWN_BODY_BAG, &[O(living), I(1)]);
    assert_eq!(interactive_markers(&w, living), 0);
}

/// The bag is made interactive by `CCObject::SetObjectInteractive(1)` (0x0069BA70, CALL at 0x006A9353), the whole function:
/// after the byte the bag's slot 0x94 (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) decides its marker. The bag
/// holds nothing when it is spawned (the items move when it is opened), so the slot answers no and an innate type 2 effect
/// a recorded bag still carried is ended (`RemoveInnateType2Effects` 0x0069B830).
#[test]
fn for_script_spawn_body_bag_0x006a91e0_makes_the_bag_interactive_through_set_object_interactive() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    item(&mut w, c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    assert_eq!(w.get(bag).unwrap().state["interactive"], 1);
    assert_eq!(interactive_markers(&w, bag), 0, "an empty bag shows none");
    w.get_mut(bag).unwrap().effects = vec![crate::game::effects::EffectData {
        id: 9001,
        kind: INTERACTIVE_EFFECT_TYPE,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    }]
    .into();
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(
        interactive_markers(&w, bag),
        0,
        "the recorded bag's stale marker is ended"
    );
}
