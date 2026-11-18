//! The items' requirements: usable. Whether a creature can use an item (`CCCreature::ForScript_CanUseItem` 0x006AE8B0 and what it
//! is made of: the requirements 0x00755270 and 0x006ACEB0, the restrictions 0x006ACF60, the equipment layout 0x006A3EB0, the
//! places held for an item's use 0x007A8600), whether a slot takes an item (`CanEquipItemInSlot` 0x006AF630), the numbers
//! a hand's weapon gives a script (0x006A8680, 0x006A86F0, 0x006A87E0), the weapon style and the appearance rebuild
//! (`SetAppearance` 0x006C1400, `BuildModel` 0x006BDC70), what a worn hand item is given (0x006C16E0) and the on-hit events
//! a blow raises (0x006A6080). The mechanisms are the files beside: `can_use`, `requirement`, `restriction`, `reservation`,
//! `layout`, `tooltip`, `can_equip`, `hand`, `style`, `appearance`, `hand_items` and `on_hit`.
//!
//! The interface's questions (the requirement lines of a tooltip, the movie's can-use question) are lodged here, the
//! interface's at its rollout.

use std::collections::HashMap;

use super::*;
use crate::game::items::ItemTemplate;
use crate::game::items::equipment::build_model;
use crate::scripting::commands::names::{
    CAN_USE_ITEM, GET_EVENT_CREATOR, GET_EVENT_TARGET, SET_APPEARANCE_TYPE, SET_CAN_USE_ITEM, SET_CREATURE_GENDER,
    SET_CREATURE_RACIAL_TYPE, SET_ITEM_HERALDRY, SET_ITEM_MATERIAL_TYPE, SET_LOCAL_INT, SET_LOCAL_OBJECT,
};
use crate::world::game::Data;

mod appearance;
mod can_equip;
mod can_use;
mod hand;
mod hand_items;
mod layout;
mod on_hit;
mod requirement;
mod reservation;
mod restriction;
mod style;
mod tooltip;

// Fixtures

/// GDA table 161, `equipmentlayout` (`CCCreature::LoadEquipmentLayout` 0x006A3EB0).
const EQUIPMENT_LAYOUT: i32 = 161;
/// Combat Magic (ability 0x427F), which makes a strength requirement read as magic (`CCItem::GetRequirement` 0x00755270).
const COMBAT_MAGIC: i32 = 17_023;
/// The event an item's restriction script is run on (`MeetsItemPropertyCondition` 0x006ACF60).
const EVENT_RESTRICTION: i32 = 70;
/// An item's property that ignores its requirements: globals.gda row 18's `Value` in [`sheets`] (`CCItem::IgnoresRequirements`).
const IGNORES: i32 = 10_000;
/// A restriction of itemprps in [`sheets`]: IPType 3, ConditionScript "cond_500", named by string 200.
const RESTRICTION_PROPERTY: i32 = 500;
/// A property of itemprps in [`sheets`] that is not a restriction (IPType 1) and has the ConditionScript "cond_502".
const NOT_A_RESTRICTION: i32 = 502;
/// The base item of the tests' "plain" template: it asks nothing and has no EquippableSlots cell.
const PLAIN_BASE: i32 = 9;
/// The base item of the tests' "sword" template in [`sheets`]: it asks 12.9 strength and 10 dexterity.
const DEMANDING_BASE: i32 = 2;
/// The properties a requirement names (properties.gda rows of [`sheets`]).
const STRENGTH: i32 = 1;
const DEXTERITY: i32 = 2;
const MAGIC: i32 = 4;
/// What [`sheets`] asks of a creature for [`DEMANDING_BASE`].
const STRENGTH_ASKED: f32 = 12.9;
const DEXTERITY_ASKED: f32 = 10.0;
/// A cell no command and no event has: left under a command's two arguments.
const UNDER: i32 = 42;
/// A named bool for a row's item state.
const DAMAGED: bool = true;
const WHOLE: bool = false;
/// A named bool for a row's answer.
const USABLE: bool = true;
const REFUSED: bool = false;

/// A world with the item tables and a template "plain" (base item [`PLAIN_BASE`]) added.
fn usable_game() -> Game {
    let mut g = Game::new();
    add_template(&mut g, "plain", PLAIN_BASE);
    g
}

/// The template `resref` of base item `base`: one in a stack, no ability, its tag the resref.
fn add_template(g: &mut Game, resref: &str, base: i32) {
    let template = ItemTemplate {
        base_item: base,
        stack: 1,
        tag: resref.into(),
        ability: -1,
        ..Default::default()
    };
    g.data.items.insert(resref.into(), template);
}

/// bitm_base's cell `column` of row `base`, an int.
fn base_int(g: &mut Game, column: &str, base: i32, value: i32) {
    g.data.ints.insert(
        (crate::game::items::BITM_BASE, column.to_ascii_lowercase(), base),
        value,
    );
}

/// `who`'s total of `property` (a creature's attribute), as a creature with nothing else on it has it.
fn set_total(g: &mut Game, who: u32, property: i32, value: f32) {
    let properties = &mut g.w.get_mut(who).unwrap().properties;
    properties.store(property, crate::world::properties::BASE, value);
}

/// The scripts a restriction names, by name; any other name is not there to load.
#[derive(Default)]
struct Conditions(HashMap<String, Arc<Script>>);

impl Conditions {
    fn with(mut self, name: &str, mut ops: Vec<Op>) -> Self {
        ops.push(Op::Retn);
        self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
        self
    }
}

impl Scripts for Conditions {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// SetCanUseItem(creature, value), as a script's ops.
fn sets_can_use(creature: u32, value: i32) -> Vec<Op> {
    vec![
        Op::Const(I(value)),
        Op::Const(O(creature)),
        Op::Action {
            command: SET_CAN_USE_ITEM,
            args: 2,
        },
    ]
}

/// A script's ops that keep the event it runs on in the locals of `on`: "kind", "creator" and "target", "object0" and
/// "object1", and "int0".
fn notes_event(on: u32) -> Vec<Op> {
    let event = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let keep = |command: u16, name: &str| [Op::Const(s(name)), Op::Const(O(on)), Op::Action { command, args: 3 }];
    let mut ops = Vec::new();
    for (get, set, name) in [
        (GET_EVENT_TYPE, SET_LOCAL_INT, "kind"),
        (GET_EVENT_CREATOR, SET_LOCAL_OBJECT, "creator"),
        (GET_EVENT_TARGET, SET_LOCAL_OBJECT, "target"),
    ] {
        ops.extend([event(), Op::Action { command: get, args: 1 }]);
        ops.extend(keep(set, name));
    }
    for (index, name) in [(0, "object0"), (1, "object1")] {
        ops.extend([
            Op::Const(I(index)),
            event(),
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
        ]);
        ops.extend(keep(SET_LOCAL_OBJECT, name));
    }
    ops.extend([
        Op::Const(I(0)),
        event(),
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
    ]);
    ops.extend(keep(SET_LOCAL_INT, "int0"));
    ops
}

/// The tables of the requirement tests, as plain cells: by column name and by hashed column, the rows of the tables
/// that have a row list, and the talk table.
#[derive(Default)]
struct Sheets {
    ints: HashMap<(i32, &'static str, i32), i32>,
    floats: HashMap<(i32, &'static str, i32), f32>,
    strings: HashMap<(i32, &'static str, i32), String>,
    hashed_ints: HashMap<(i32, u32, i32), i32>,
    hashed_strings: HashMap<(i32, u32, i32), String>,
    hashed_floats: HashMap<(i32, u32, i32), f32>,
    rows: HashMap<i32, Vec<i32>>,
    talk: HashMap<i32, String>,
}

impl Data for Sheets {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        self.ints
            .iter()
            .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
            .map(|(_, v)| *v)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        self.floats
            .iter()
            .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
            .map(|(_, v)| *v)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        self.strings
            .iter()
            .find(|((t, c, r), _)| (*t, *c, *r) == (table, column, row))
            .map(|(_, v)| v.clone())
    }

    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.hashed_ints.get(&(table, column_hash as u32, row)).copied()
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.hashed_strings.get(&(table, column_hash as u32, row)).cloned()
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.hashed_floats.get(&(table, column_hash as u32, row)).copied()
    }

    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        self.rows.get(&table).map(|r| r.len() as i32)
    }

    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        self.rows.get(&table)?.get(index as usize).copied()
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talk.get(&id).cloned()
    }
}

/// globals.gda's `Value` cell of row 18, which `CCItem::IgnoresRequirements` (0x00755E50) reads.
fn set_ignore_global(sheets: &mut Sheets, value: f32) {
    let key = (
        crate::TABLE_GLOBAL,
        crate::game::items::can_use::GLOBAL_VALUE_COLUMN as u32,
        crate::game::items::can_use::IGNORE_REQUIREMENTS_ROW,
    );
    sheets.hashed_floats.insert(key, value);
}

/// The tables of the requirement tests. [`DEMANDING_BASE`] asks [`STRENGTH_ASKED`] strength and [`DEXTERITY_ASKED`]
/// dexterity; `properties` names strength (string 100) and magic (101), dexterity only by its label "Dex"; the restriction
/// [`RESTRICTION_PROPERTY`] is named (string 200), 501 only labelled, [`NOT_A_RESTRICTION`] is of another type;
/// `equipmentlayout` gives every creature the slots 0xFF and the tag "dog" 0x100 alone; globals.gda's ignore-requirements
/// cell holds [`IGNORES`]. Material 7 is of the rule 3, whose first mod adds 2 to either requirement.
fn sheets() -> Sheets {
    use crate::game::items::can_use::{
        ITEM_PROPERTY_LABEL, ITEM_PROPERTY_NAME, ITEM_PROPERTY_TYPE, PROPERTIES, PROPERTY_LABEL, PROPERTY_NAME,
        REQUIRES, RESTRICTION,
    };
    use crate::game::items::{BITM_BASE, ITEM_PROPERTIES, MATERIAL_RULES, MATERIAL_TYPES};
    let mut s = Sheets::default();
    set_ignore_global(&mut s, IGNORES as f32);
    s.ints.insert((BITM_BASE, "ReqProp1", DEMANDING_BASE), STRENGTH);
    s.ints.insert((BITM_BASE, "ReqProp2", DEMANDING_BASE), DEXTERITY);
    s.floats
        .insert((BITM_BASE, "ReqProp1Val", DEMANDING_BASE), STRENGTH_ASKED);
    s.floats
        .insert((BITM_BASE, "ReqProp2Val", DEMANDING_BASE), DEXTERITY_ASKED);
    s.ints.insert((MATERIAL_TYPES, "Material", 7), 3);
    s.floats.insert((MATERIAL_RULES, "ReqProp1Mod", 3), 2.0);
    s.floats.insert((MATERIAL_RULES, "ReqProp2Mod", 3), 100.0);
    // The property of a row is the row's index (`LoadDefinitions` 0x007964F0), so the rows run from 0.
    s.rows.insert(PROPERTIES, (0..=MAGIC).collect());
    s.hashed_ints.insert((PROPERTIES, PROPERTY_NAME, STRENGTH), 100);
    s.hashed_ints.insert((PROPERTIES, PROPERTY_NAME, MAGIC), 101);
    s.hashed_strings
        .insert((PROPERTIES, PROPERTY_LABEL, DEXTERITY), "Dex".into());
    s.rows
        .insert(ITEM_PROPERTIES, vec![RESTRICTION_PROPERTY, 501, NOT_A_RESTRICTION]);
    for (property, kind) in [
        (RESTRICTION_PROPERTY, RESTRICTION),
        (501, RESTRICTION),
        (NOT_A_RESTRICTION, 1),
    ] {
        s.hashed_ints
            .insert((ITEM_PROPERTIES, ITEM_PROPERTY_TYPE, property), kind);
    }
    s.ints
        .insert((ITEM_PROPERTIES, "IPType", RESTRICTION_PROPERTY), RESTRICTION);
    s.ints.insert((ITEM_PROPERTIES, "IPType", NOT_A_RESTRICTION), 1);
    s.strings.insert(
        (ITEM_PROPERTIES, "ConditionScript", RESTRICTION_PROPERTY),
        "cond_500".into(),
    );
    s.strings.insert(
        (ITEM_PROPERTIES, "ConditionScript", NOT_A_RESTRICTION),
        "cond_502".into(),
    );
    s.hashed_ints
        .insert((ITEM_PROPERTIES, ITEM_PROPERTY_NAME, RESTRICTION_PROPERTY), 200);
    s.hashed_strings
        .insert((ITEM_PROPERTIES, ITEM_PROPERTY_LABEL, 501), "Lbl".into());
    s.rows.insert(EQUIPMENT_LAYOUT, vec![0, 1]);
    s.strings.insert((EQUIPMENT_LAYOUT, "Tag", 0), "DEFAULT".into());
    s.strings.insert((EQUIPMENT_LAYOUT, "Tag", 1), "dog".into());
    s.ints.insert((EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", 0), 0xFF);
    s.ints.insert((EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", 1), 0x100);
    s.talk.insert(REQUIRES, "Requires".into());
    s.talk.insert(100, "Strength".into());
    s.talk.insert(101, "Magic".into());
    s.talk.insert(200, "Mages only".into());
    s
}

/// CanUseItem run as a script command with the creature cell on top and the item cell under it, `below` pushed first:
/// what it left on the stack. The run is over `sheets` with the scripts `conditions`.
fn can_use_command(
    g: &mut Game,
    sheets: &Sheets,
    conditions: &mut Conditions,
    below: Option<Value>,
    cells: [Value; 2],
) -> Vec<Value> {
    let [creature_cell, item_cell] = cells;
    let mut ops: Vec<Op> = below.into_iter().map(Op::Const).collect();
    ops.extend([
        Op::Const(item_cell),
        Op::Const(creature_cell),
        Op::Action {
            command: CAN_USE_ITEM,
            args: 2,
        },
        Op::Retn,
    ]);
    let script = Arc::new(Script::assemble("contract", ops));
    let mut machine = Machine::default();
    let mut f = crate::scripting::delivery::functions(&mut g.w);
    f.game.tables = Some(sheets);
    f.game.scripts = Some(conditions);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// Whether the script command CanUseItem answers 1 for the creature and the item.
fn can_use(g: &mut Game, sheets: &Sheets, conditions: &mut Conditions, creature: u32, item: u32) -> bool {
    can_use_command(g, sheets, conditions, None, [O(creature), O(item)]) == [I(1)]
}

/// A creature outside the party and an item of `resref` that no one holds.
fn stranger_and_item(g: &mut Game, resref: &str) -> (u32, u32) {
    (g.stranger(), g.loose(resref))
}

/// A creature outside the party with a sword in its main hand, made as a script does, active, its own sound set its default:
/// the creature and the sword.
fn built(g: &mut Game) -> (u32, u32) {
    let c = g.stranger();
    g.w.get_mut(c).unwrap().active = true;
    let sword = g.create("sword", c, 1);
    assert!(g.equip(c, sword, MAIN, -1));
    crate::world::creature::set_sound_set::set_sound_set(&mut g.w, c, "ss_own", true);
    (c, sword)
}

/// The appearance row of a dragon in the test tables: its combat tree is not a humanoid's.
const DRAGON: i32 = 4;
/// The appearance row of a humanoid in the test tables (apr_base's CombatModelTree "combat_humanoid").
const HUMANOID: i32 = 0;
/// Another humanoid row, which a test gives the tree "combat_humanoid.anb" (the row 0's model kind is not a humanoid's to
/// `BuildModel`, 0x006BDD57).
const OTHER_HUMANOID: i32 = 1;
/// A gender, a race, a heraldry and a material that differ from those of a creature and its sword made in the tests.
const NEW_GENDER: i32 = 2;
const NEW_RACE: i32 = 3;
const HERALDRY: i32 = 2;
const MATERIAL: i32 = 2;

/// What is done to a creature wearing a sword in its main hand: the script commands that set its appearance row, gender,
/// race, or a worn or an unworn item's heraldry or material, and a rebuild of its model asked changed or not.
#[derive(Clone, Copy)]
enum Change {
    AppearanceRow(i32),
    Gender(i32),
    Race(i32),
    WornHeraldry,
    WornMaterial,
    SpareHeraldry,
    RebuildChanged,
    RebuildUnchanged,
}

/// `change` made to the creature `c` wearing `sword`.
fn make_change(g: &mut Game, c: u32, sword: u32, change: Change) {
    let spare = g.loose("sword");
    match change {
        Change::AppearanceRow(row) => _ = g.call(c, SET_APPEARANCE_TYPE, &[O(c), I(row), I(0)]),
        Change::Gender(gender) => _ = g.call(c, SET_CREATURE_GENDER, &[O(c), I(gender)]),
        Change::Race(race) => _ = g.call(c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]),
        Change::WornHeraldry => _ = g.call(c, SET_ITEM_HERALDRY, &[O(sword), I(HERALDRY)]),
        Change::WornMaterial => _ = g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(MATERIAL)]),
        Change::SpareHeraldry => _ = g.call(c, SET_ITEM_HERALDRY, &[O(spare), I(HERALDRY)]),
        Change::RebuildChanged => g.with(|f| build_model(f, c, true)),
        Change::RebuildUnchanged => g.with(|f| build_model(f, c, false)),
    }
}

/// The weapon style the creature `c` has now.
fn weapon_style_of(g: &mut Game, c: u32) -> i32 {
    g.with(|f| f.weapon_style(c))
}
