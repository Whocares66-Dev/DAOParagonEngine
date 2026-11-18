//! Tests of items: their script functions, equipping, the inventory, the weapon style and ammunition.

use crate::math::Vec3;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_SUB_ITEM, ADD_ITEM_VISUAL_EFFECT, COUNT_ITEMS_BY_TAG, CREATE_ITEM_ON_OBJECT,
    DESTROY_OBJECT, EQUIP_ITEM, GET_BASE_ITEM_TYPE, GET_CREATURE_MONEY, GET_ITEM_ABILITY_ID, GET_ITEM_ATTACK_RATING,
    GET_ITEM_EQUIP_SLOT, GET_ITEM_HERALDRY, GET_ITEM_IN_EQUIP_SLOT, GET_ITEM_MATERIAL_PROGRESSION,
    GET_ITEM_MATERIAL_TYPE, GET_ITEM_POSSESSED_BY, GET_ITEM_PROPERTIES, GET_ITEM_PROPERTY_POWER, GET_ITEM_STACK_SIZE,
    GET_ITEM_STAT, GET_ITEM_SUB_ITEMS, GET_ITEM_VALUE, GET_ITEM_VISUAL_EFFECTS_IDS, GET_ITEMS_IN_INVENTORY,
    GET_MAX_INVENTORY_SIZE, GET_MAX_ITEM_STACK_SIZE, GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING,
    GET_WEAPON_BASE_DAMAGE, GET_WEAPON_STYLE, IS_ITEM_DROPPABLE, IS_ITEM_IRREMOVABLE, LOAD_ITEMS_FROM_TEMPLATE,
    MOVE_ALL_ITEMS, MOVE_ITEM, REMOVE_ALL_ITEM_VISUAL_EFFECTS, REMOVE_ITEM, REMOVE_ITEM_PROPERTY, REMOVE_ITEM_SUB_ITEM,
    REMOVE_ITEM_VISUAL_EFFECT, REMOVE_ITEMS_BY_TAG, RESTORE_FOLLOWER_INVENTORY, RESTORE_PARTY_INVENTORY,
    SCALE_EQUIPPED_ITEMS, SET_APPEARANCE_TYPE, SET_CREATURE_GENDER, SET_CREATURE_MONEY, SET_CREATURE_RACIAL_TYPE,
    SET_FOLLOWER_STATE, SET_ITEM_ABILITY_ID, SET_ITEM_HERALDRY, SET_ITEM_IRREMOVABLE, SET_ITEM_MATERIAL_TYPE,
    SET_ITEM_STACK_SIZE, SET_MAX_INVENTORY_SIZE, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY, SWITCH_WEAPON_SET,
    UNEQUIP_ITEM,
};
use std::collections::HashMap;
use std::sync::Arc;

use super::saved::{Holding, SavedItem, restore_item};
use super::*;
use crate::game::items::item_props::{EVENT_ITEM_ONHIT, landed_blow};
use crate::gui::GameMode;
use crate::scripting::commands::{Functions, NO_PERM_DEATH_CLEAR};
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

#[test]
fn inventory_size_kept_and_items_none() {
    let mut world = World::default();
    // SetMaxInventorySize(80, OBJECT_INVALID); then GetMaxInventorySize(OBJECT_INVALID),
    // CountItemsByTag(OBJECT_SELF, "x") and GetItemPossessedBy(OBJECT_SELF, "x") left on the
    // stack.
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Const(Value::Int(80)),
            Op::Action {
                command: SET_MAX_INVENTORY_SIZE,
                args: 2,
            },
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Action {
                command: GET_MAX_INVENTORY_SIZE,
                args: 1,
            },
            Op::Const(Value::String(Arc::from("x"))),
            Op::SelfObject,
            Op::Action {
                command: COUNT_ITEMS_BY_TAG,
                args: 2,
            },
            Op::Const(Value::String(Arc::from("x"))),
            Op::SelfObject,
            Op::Action {
                command: GET_ITEM_POSSESSED_BY,
                args: 2,
            },
            Op::Retn,
        ],
    ));
    let hero = world.hero();
    // GetMaxInventorySize's OBJECT_INVALID is the controlled creature (0x005D5CA0 at 0x0066C2D5): the hero, controlled.
    world.party_state.selection.put(&[hero]);
    let mut machine = Machine::default();
    machine.caller = hero;
    machine.run(&script, &mut Functions::new(&mut world)).unwrap();
    assert_eq!(
        machine.stack(),
        [Value::Int(80), Value::Int(0), Value::Object(OBJECT_INVALID)]
    );
    assert_eq!(world.max_slots(hero), 80);
}

#[test]
fn stores_keep_their_values() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut w = World::default();
    let store = w.add(ObjectType::Store, "store", "store", w.module(), Vec3::ZERO);
    // Infinite money and no price limit until set.
    assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(-1)]);
    assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(-1)]);
    // GetStoreMarkUp and GetStoreMarkDown answer the MaxBuyPrice (0x0065AB50).
    assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(-1)]);
    call(&mut w, store, 451, &[O(store), I(90)]);
    call(&mut w, store, 453, &[O(store), I(150)]);
    call(&mut w, store, 314, &[O(store), I(25)]);
    assert_eq!(call(&mut w, store, 450, &[O(store)]), [I(90)]);
    assert_eq!(call(&mut w, store, 452, &[O(store)]), [I(90)]);
    assert_eq!(call(&mut w, store, 313, &[O(store)]), [I(90)]);
    let d = w.get(store).unwrap().store.as_ref().unwrap();
    assert_eq!((d.markup(), d.markdown()), (150, 25));
    // SetStoreMoney is the getter: the money pushed, nMoney left on the stack, nothing set.
    assert_eq!(call(&mut w, store, 449, &[O(store), I(500)]), [I(500), I(-1)]);
    assert_eq!(call(&mut w, store, 448, &[O(store)]), [I(-1)]);
    // Anything not a store: the defaults, and nothing kept.
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let made = w.get(chest).unwrap().state.clone();
    call(&mut w, store, 451, &[O(chest), I(7)]);
    assert!(w.get(chest).unwrap().state == made && w.get(chest).unwrap().store.is_none());
    assert_eq!(call(&mut w, store, 450, &[O(chest)]), [I(-1)]);
    assert_eq!(call(&mut w, store, 452, &[O(chest)]), [I(100)]);
    assert_eq!(call(&mut w, store, 313, &[O(OBJECT_INVALID)]), [I(100)]);
    // No item: no sub-items, no stack, cannot be used.
    assert_eq!(
        call(&mut w, store, 821, &[O(OBJECT_INVALID)]),
        [Value::array(0x43, vec![])]
    );
    assert_eq!(call(&mut w, store, 299, &[O(OBJECT_INVALID)]), [I(0)]);
    assert_eq!(call(&mut w, store, 812, &[O(store), O(OBJECT_INVALID)]), [I(0)]);
}

/// The tables and templates a few items need: bitm_base, itemstatdefines, itemstats,
/// materialtypes and materialrules as the game's rows have them (cut down), robes, light
/// boots of material type 60 (leather, Material 2 here), a longsword, a greatsword, a kite
/// shield and arrows; the template "mage" equips the robe (4) and boots (6) and carries a
/// sword in its backpack.
#[derive(Default)]
pub(super) struct Tables {
    pub(super) ints: HashMap<(i32, String, i32), i32>,
    pub(super) floats: HashMap<(i32, String, i32), f32>,
    pub(super) strings: HashMap<(i32, String, i32), String>,
    pub(super) items: HashMap<String, ItemTemplate>,
    creatures: HashMap<String, TemplateItems>,
    placeables: HashMap<String, Vec<TemplateItem>>,
}

impl Tables {
    pub(super) fn new() -> Self {
        let mut t = Tables::default();
        let mut int = |table, column: &str, row, v| _ = t.ints.insert((table, column.to_ascii_lowercase(), row), v);
        // bitm_base: EquippableSlots, Type, StackSize, Ammo.
        for (base, slots, kind, stack, ammo) in [
            (38, 16, 4, 1, 0),  // clothing
            (1, 64, 4, 1, 0),   // light boots
            (2, 3, 2, 1, 0),    // longsword
            (5, 1, 2, 1, 0),    // greatsword
            (6, 2, 3, 1, 0),    // kite shield
            (19, 1, 6, 1, 27),  // shortbow
            (27, 4, 7, 99, 0),  // arrows
            (20, 1, 6, 1, 28),  // crossbow
            (28, 4, 7, 99, 0),  // bolts
            (21, 1, 5, 1, 101), // staff
            (101, 4, 7, 1, 0),  // the staff's bolt
        ] {
            int(BITM_BASE, "EquippableSlots", base, slots);
            int(BITM_BASE, "Type", base, kind);
            int(BITM_BASE, "StackSize", base, stack);
            int(BITM_BASE, "Ammo", base, ammo);
        }
        // bitm_base: WeaponWield (a longsword 2, a greatsword 3), BaseDamage.
        // A bow's projectile is its ammunition's (the core table's bows have none of their own).
        int(BITM_BASE, "Projectile", 27, 1);
        int(BITM_BASE, "Projectile", 28, 2);
        int(BITM_BASE, "Projectile", 101, 6);
        // A bow's own Projectile is never read (the engine's is the ammunition's).
        int(BITM_BASE, "Projectile", 19, 9);
        int(BITM_BASE, "WeaponWield", 2, 2);
        int(BITM_BASE, "WeaponWield", 5, 3);
        int(BITM_BASE, "BaseDamage", 2, 7);
        int(MATERIAL_TYPES, "Material", 60, 2);
        // apr_base's CombatModelTree: appearance 0 a humanoid's (as 1 to 3 have it), 4 a
        // dragon's.
        t.strings.insert(
            (TABLE_APPEARANCE, "combatmodeltree".into(), 0),
            "combat_humanoid.anb".into(),
        );
        t.strings.insert(
            (TABLE_APPEARANCE, "combatmodeltree".into(), 4),
            "c_dragona_cbt.anb".into(),
        );
        int(MATERIAL_TYPES, "Material", 82, 0);
        // TS_Material: progression 45 (all leather, cut down) is material type 82 at column 1,
        // 60 at columns 2, 3 and 8.
        int(TS_MATERIAL, "Material1", 45, 82);
        int(TS_MATERIAL, "Material2", 45, 60);
        int(TS_MATERIAL, "Material3", 45, 60);
        // bitm_base's ShowMaterial: boots show theirs; areadata 54's TargetLevel 7.
        int(BITM_BASE, "ShowMaterial", 1, 1);
        int(TABLE_AREA_DATA, "TargetLevel", 54, 7);
        int(TS_MATERIAL, "Material8", 45, 60);
        for (id, label, property) in [(1, "Armor", 11), (2, "Damage", 0), (3, "Defense", 10)] {
            int(ITEM_STAT_DEFINES, "CreatureProp", id, property);
            t.strings.insert((ITEM_STAT_DEFINES, "label".into(), id), label.into());
        }
        let mut float = |table, column: &str, row, v| _ = t.floats.insert((table, column.to_ascii_lowercase(), row), v);
        float(BITM_BASE, "CombatRating", 2, 2.0);
        float(ITEM_STATS, "Armor", 1, 0.75);
        float(ITEM_STATS, "Damage", 2, 7.0);
        float(ITEM_STATS, "Defense", 6, 5.0);
        float(MATERIAL_RULES, "Armor", 2, 1.2);
        float(MATERIAL_RULES, "Damage", 2, 1.1);
        float(MATERIAL_RULES, "Defense", 2, 0.0);
        float(BITM_BASE, "CombatRating", 2, 2.0);
        // A shortbow's Range, and a melee weapon's (a greatsword, which does not make it ranged).
        float(BITM_BASE, "Range", 19, 45.0);
        float(BITM_BASE, "Range", 5, 90.0);
        // itemprps: 1002 Increase Willpower (passive, modify property 3, 1 per power), 4001 +Fire damage (on hit).
        for (row, ip, effect, int0, float0) in [(1002, 1, 1012, 3, 1.0), (4001, 2, 1013, 2, 1.0)] {
            int(107, "IPType", row, ip);
            int(107, "Effect", row, effect);
            int(107, "Int0", row, int0);
            float(107, "Float0", row, float0);
        }
        for row in [1002, 4001] {
            t.strings.insert((107, "scalingvector".into(), row), "Float0".into());
        }
        let item = |base, material, tag: &str| ItemTemplate {
            base_item: base,
            material,
            stack: 1,
            tag: tag.into(),
            ability: -1,
            ..Default::default()
        };
        for (resref, base, material) in [
            ("robe", 38, 82),
            ("boots", 1, 60),
            ("sword", 2, 60),
            ("greatsword", 5, 60),
            ("shield", 6, 60),
            ("arrows", 27, 0),
        ] {
            t.items.insert(resref.into(), item(base, material, resref));
        }
        // A robe with +2 Willpower and a fire brand; a duplicate property is dropped and one with power 0 kept (the template load, `CCItem::ReadFields` 0x007572D0, drops only -1s and an id the item has).
        t.items.insert(
            "wise_robe".into(),
            ItemTemplate {
                properties: vec![(1002, 2), (4001, 1), (1002, 5), (1003, 0)],
                ..item(38, 82, "wise_robe")
            },
        );
        // Boots that scale (MaterialProgress 45), and a shortbow.
        let mut scaling = item(1, 60, "scaling_boots");
        scaling.material_progress = 45;
        t.items.insert("scaling_boots".into(), scaling);
        t.items.insert("bow".into(), item(19, 0, "bow"));
        let entry = |resref: &str, slot| TemplateItem {
            resref: resref.into(),
            stack: Some(1),
            slot,
            set: -1,
            droppable: Some(false),
            stealable: Some(false),
            infinite: None,
        };
        t.creatures.insert(
            "mage".into(),
            TemplateItems {
                equipped: vec![entry("robe", 4), entry("boots", 6)],
                backpack: vec![entry("sword", 255)],
            },
        );
        t.placeables.insert(
            "chest".into(),
            vec![
                TemplateItem {
                    stack: Some(3),
                    droppable: Some(true),
                    ..entry("sword", 255)
                },
                entry("robe", 255),
                entry("nothing", 255),
            ],
        );
        t
    }
}

impl Data for Tables {
    /// Every placeable's state offers a primary action (a body bag's use).
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([3, 0, 0, 0, 0, 0, 0])
    }
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        self.ints.get(&(table, column.to_ascii_lowercase(), row)).copied()
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
        self.floats.get(&(table, column.to_ascii_lowercase(), row)).copied()
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
        self.strings.get(&(table, column.to_ascii_lowercase(), row)).cloned()
    }
    /// A variation worksheet exists where one of its cells was given; the equipment layout is read as absent.
    fn m2da_rows(&self, table: i32, _file: &str) -> Option<i32> {
        let count = self
            .ints
            .keys()
            .filter(|k| k.0 == table && k.1 == "defaultammovariation")
            .count();
        (count > 0).then_some(count as i32)
    }
    /// globals.gda: row 18 (`ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`) of the `Value` column (hash 0x3FC13DE1) holds 10000,
    /// which `CCItem::IgnoresRequirements` (0x00755E50) reads; no other cell.
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        use crate::game::items::can_use::{GLOBAL_VALUE_COLUMN, IGNORE_REQUIREMENTS_ROW};
        ((table, column_hash, row) == (crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, IGNORE_REQUIREMENTS_ROW))
            .then_some(10_000.0)
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        self.items.get(resref).cloned()
    }
    fn creature_items(&self, resref: &str) -> Option<TemplateItems> {
        self.creatures.get(resref).cloned()
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == "mage.utc").then(|| crate::world::game::ObjectTemplate {
            tag: "a_mage".into(),
            script: String::new(),
            locals: Default::default(),
            state: Vec::new(),
            abilities: Vec::new(),
            perception_range: None,
            appearance: 12,
            dialog: String::new(),
            sound_set: String::new(),
            head_morph: String::new(),
        })
    }
    fn placeable_items(&self, resref: &str) -> Vec<TemplateItem> {
        self.placeables.get(resref).cloned().unwrap_or_default()
    }
}

/// Calls a script function with arguments, with the tables, and answers what it left.
pub(super) fn call(world: &mut World, data: &Tables, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    call_over(world, data, caller, command, None, args)
}

/// As [`call`], with `below` pushed first, under the arguments and not one of them: what the function leaves of the
/// stack it did not take.
fn call_over(
    world: &mut World,
    data: &Tables,
    caller: u32,
    command: u16,
    below: Option<Value>,
    args: &[Value],
) -> Vec<Value> {
    let mut ops: Vec<Op> = below.into_iter().map(Op::Const).collect();
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(world);
    f.data = Some(data);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

use Value::{Float as F, Int as I, Object as O};

/// A resource cell: what the exe's `StackPopResource` (0x00A2F5F0) takes where a command wants a resource.
pub(super) fn r(text: &str) -> Value {
    Value::Resource(Arc::from(text))
}

pub(super) fn s(text: &str) -> Value {
    Value::String(Arc::from(text))
}

pub(super) fn armour(w: &World, c: u32) -> f32 {
    crate::game::combat::property(w.get(c).unwrap(), 11, crate::world::properties::TOTAL)
}

fn creature(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// `GuiFSCommand::GetItemStat` 0x007152F0: a movie's "<item> <stat>" answers the item's GetItemStat of the stat, as the
/// script's GetItemStat does (0.75 armour times leather's 1.2); an id no item has (a creature's, or none) answers nothing.
#[test]
fn get_item_stat_fs_command_0x007152f0_answers_the_items_stat() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = boots[..] else { panic!("{boots:?}") };
    let stat = crate::gui::system::gui_fs_command_get_item_stat(&w, &data, &format!("{boots} 1"));
    assert_eq!(stat, Some(0.75 * 1.2));
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_STAT, &[O(boots), I(1)]),
        [F(0.75 * 1.2)]
    );
    assert_eq!(
        crate::gui::system::gui_fs_command_get_item_stat(&w, &data, &format!("{c} 1")),
        None
    );
    assert_eq!(crate::gui::system::gui_fs_command_get_item_stat(&w, &data, "x 1"), None);
}

/// Creates the item `resref` in `c`'s backpack, as CreateItemOnObject does, and answers it.
fn created(w: &mut World, data: &Tables, c: u32, resref: &str) -> u32 {
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r(resref), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(item)] = made[..] else { panic!("{made:?}") };
    item
}

/// GetItemStat 0x00665670: the object is popped first (StackPopObject at 0x00665685), the stat second (StackPopInteger at
/// 0x006656AC), and one float is pushed (StackPushFloat at 0x006656EC), whatever else is on the stack left.
#[test]
fn get_item_stat_0x00665670_pops_the_object_then_the_stat_and_pushes_one_float() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    // The object on top, the stat under it, a third cell under both left as it was.
    let (done, stack) = run_item_stat(&mut w, &data, c, &[I(42), I(1), O(boots)]);
    assert!(done.is_ok(), "{done:?}");
    assert_eq!(stack, [I(42), F(0.75 * 1.2)]);
}

/// Pushes `cells` in order (the last on top), runs GetItemStat with its two arguments, and answers how the run ended
/// and the stack it left.
fn run_item_stat(w: &mut World, data: &Tables, caller: u32, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: GET_ITEM_STAT,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(w);
    f.data = Some(data);
    let done = machine.run(&script, &mut f).map_err(|e| e.to_string());
    (done, machine.stack().to_vec())
}

/// GetItemStat 0x00665670: for an item, `ForScript_GetItemStat` 0x00753CE0 (CALL at 0x006656D5) on it: itemstats at its
/// base item's row in the column itemstatdefines' Label names, times its material's materialrules factor (a factor at or
/// below 0 counts as 1); a stat its base item has no value for is 0.
#[test]
fn get_item_stat_0x00665670_answers_the_items_stat_with_its_material() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    let sword = created(&mut w, &data, c, "sword.uti");
    let shield = created(&mut w, &data, c, "shield.uti");
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_STAT, &[O(boots), I(1)]),
        [F(0.75 * 1.2)]
    );
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STAT, &[O(sword), I(2)]), [F(7.0 * 1.1)]);
    // Leather's Defense factor is 0: the stat as it is.
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STAT, &[O(shield), I(3)]), [F(5.0)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STAT, &[O(boots), I(3)]), [F(0.0)]);
}

/// GetItemStat 0x00665670: an object that is no item (GetItemById 0x005D5870 null, JZ at 0x006656CC) pushes the 0.0 stored
/// at 0x006656C4: OBJECT_INVALID, a creature, an id no object has.
#[test]
fn get_item_stat_0x00665670_answers_zero_for_what_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    for o in [OBJECT_INVALID, c, 0x7FFF_0000] {
        assert_eq!(call(&mut w, &data, c, GET_ITEM_STAT, &[O(o), I(1)]), [F(0.0)], "{o:#x}");
    }
}

/// GetItemStat 0x00665670: with no stat to pop (StackPopInteger failing, JZ at 0x006656B3) the command fails (-0x27F,
/// 0x0066568E) and pushes no float.
#[test]
fn get_item_stat_0x00665670_fails_without_a_stat_and_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    let (done, stack) = run_item_stat(&mut w, &data, c, &[O(boots)]);
    assert!(done.is_err());
    assert!(!stack.iter().any(|v| matches!(v, F(_))), "{stack:?}");
}

#[test]
fn created_equipped_and_unequipped() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    // CreateItemOnObject("boots.uti", c): into the backpack.
    let boots = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = boots[..] else { panic!("{boots:?}") };
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
    assert_eq!(w.get(boots).unwrap().kind, ObjectType::Item);
    assert_eq!(w.get(boots).unwrap().tag, "boots");
    // A creature outside the party is told nothing of it (`CCCreature::OnItemAdded` 0x006A2EE0).
    assert_eq!(w.waiting(), 0);
    // Not a chest: refused. In its slot (255 lets it choose): 0.75 × leather's 1.2 armour.
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(4), I(-1)]),
        [I(0)]
    );
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]),
        [I(1)]
    );
    assert_eq!(w.get(c).unwrap().equipped.get(&6), Some(&boots));
    assert!(w.get(c).unwrap().inventory.is_empty());
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_IN_EQUIP_SLOT, &[I(6), O(c), I(-1)]),
        [O(boots)]
    );
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(boots)]), [I(6)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_STAT, &[O(boots), I(1)]),
        [F(0.75 * 1.2)]
    );
    // Unequipped: back to the backpack, its armour off.
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]), [I(1)]);
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
    assert_eq!(armour(&w, c), 0.0);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(boots)]), [I(255)]);
    // Equipped again and destroyed: out of its slot, its armour off.
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    call(&mut w, &data, c, DESTROY_OBJECT, &[O(boots), I(0)]);
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert_eq!(armour(&w, c), 0.0);
}

/// EquipItem (0x0065CDA0): the creature, the item, then `PopEquipSlotAndWeaponSet` (0x00651150) the slot and then the set:
/// the slot is the third argument (6, the boots' own), the set the fourth (-1, the active one).
#[test]
fn equip_item_0x0065cda0_pops_the_creature_the_item_the_slot_then_the_set() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]),
        [I(1)]
    );
    assert_eq!(w.get(c).unwrap().equipped.get(&6), Some(&boots));
}

/// UnequipItem (0x0065CDA0): only the creature and the item are popped (the 0x188 test at 0x0065CDF2 skips
/// `PopEquipSlotAndWeaponSet`); what lies under them stays on the stack.
#[test]
fn unequip_item_0x0065cda0_pops_only_the_creature_and_the_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(boots)),
            Op::Const(O(c)),
            Op::Action {
                command: UNEQUIP_ITEM,
                args: 2,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [I(7), I(1)]);
}

/// The first object not a creature (`GetCreatureById` 0x005D58C0 null, JZ at 0x0065CE31): 0 pushed, the item not moved,
/// for EquipItem and UnequipItem alike.
#[test]
fn equip_or_unequip_item_0x0065cda0_pushes_0_for_an_object_not_a_creature() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let boots = give(&mut w, &data, c, "boots.uti");
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(chest), O(boots), I(6), I(-1)]),
        [I(0)]
    );
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(chest), O(boots)]), [I(0)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&6), Some(&boots));
    assert!(w.get(chest).unwrap().inventory.is_empty());
}

/// The second object not an item (`GetItemById` 0x005D5870 null, JZ at 0x0065CE45): 0 pushed, nothing changed.
#[test]
fn equip_or_unequip_item_0x0065cda0_pushes_0_for_an_object_not_an_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let other = creature(&mut w);
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(other), I(6), I(-1)]),
        [I(0)]
    );
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(other)]), [I(0)]);
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert!(w.get(c).unwrap().inventory.is_empty());
}

/// EquipItem pushes `CCCreature::Equip`'s (0x006BC7F0) answer (MOVZX at 0x0065CE61): 0 for a slot the boots'
/// EquippableSlots refuse, the item left in the backpack; 1 for their own slot.
#[test]
fn equip_item_0x0065cda0_pushes_whether_the_item_went_to_its_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(4), I(-1)]),
        [I(0)]
    );
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]),
        [I(1)]
    );
}

/// UnequipItem pushes the done byte of `CCCreature::Unequip`'s (0x006B7690) move (MOVZX byte [EAX] at 0x0065CE73): 1, the
/// worn item out of its slot and in the backpack.
#[test]
fn unequip_item_0x0065cda0_pushes_1_and_the_item_goes_to_the_backpack() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]), [I(1)]);
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
}

/// UnequipItem asks nothing of where the item is: one already in the backpack is a move done with nothing moved, and one
/// a chest holds moves into the creature's backpack; both push 1.
#[test]
fn unequip_item_0x0065cda0_moves_an_item_not_worn_into_the_backpack() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]), [I(1)]);
    assert_eq!(w.get(c).unwrap().inventory, [boots]);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let held = give(&mut w, &data, chest, "boots.uti");
    // Another creature, with an empty backpack, so that nothing stacks with what it is given.
    let d = creature(&mut w);
    assert_eq!(call(&mut w, &data, d, UNEQUIP_ITEM, &[O(d), O(held)]), [I(1)]);
    assert!(w.get(chest).unwrap().inventory.is_empty());
    assert_eq!(w.get(d).unwrap().inventory, [held]);
    assert_eq!(w.get(held).unwrap().item.as_ref().unwrap().owner, d);
}

/// CreateItemOnObject into the party's inventory raises the "Items received" alert (`CCParty` OnItemAdded 0x006313A0, 0x00629620)
/// unless bSuppressNotification sets the flag 0x4, or the game is loading; into a creature outside the pool, none.
#[test]
fn items_made_for_the_party_raise_the_items_received_alert_unless_suppressed_or_loading() {
    let data = Tables::new();
    let mut w = World::default();
    let stranger = creature(&mut w);
    let hero = w.hero();
    let make = |w: &mut World, to: u32, suppress: i32| {
        call(
            w,
            &data,
            to,
            CREATE_ITEM_ON_OBJECT,
            &[r("boots.uti"), O(to), I(1), s(""), I(suppress), I(1)],
        );
        crate::gui::interface_queues::take_items_alert(w)
    };
    assert!(make(&mut w, hero, 0));
    assert!(!crate::gui::interface_queues::take_items_alert(&mut w), "taken once");
    assert!(!make(&mut w, hero, 1));
    assert!(!make(&mut w, stranger, 0));
    w.game_mode_controller.set_mode_for_test(GameMode::Loading);
    assert!(!make(&mut w, hero, 0));
    assert_eq!(w.inventory_flags, 0, "the flags put back after the adds");
}

/// AddItemVisualEffect (0x0065D4A0) asks the wearer +0x4A8, which only the active set's on-equip sets: an item in
/// the other weapon set has its effect stored in its record, not started; one in the active set has it started.
#[test]
fn an_item_visual_effect_waits_on_an_item_of_the_other_weapon_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let stored = made(&mut w, 2);
    let worn = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, stored, SLOT_MAIN, 1));
    assert!(f.equip(c, worn, SLOT_MAIN, -1));
    f.world.visuals.forget_shown();
    f.add_item_visual_effect(stored, 77);
    f.add_item_visual_effect(worn, 78);
    // Both in their item's record; only the worn one's started (its holder in object 0, for the host).
    let record = |w: &World, i: u32| w.get(i).unwrap().effects.clone();
    assert_eq!(record(f.world, stored).len(), 1);
    assert!(record(f.world, stored)[0].script.objects.is_empty());
    assert_eq!(record(f.world, worn)[0].script.objects, [worn]);
    let worn_id = record(f.world, worn)[0].id;
    assert_eq!(f.world.visuals.shown(), [(worn, worn_id, 78)]);
}

/// ADDITEMVFX (0x0065D4A0) pops the object first (StackPopObject at 0x0065D4D0), the integer second (StackPopInteger at
/// 0x0065D4FD): the item takes the effect, the integer is its row.
#[test]
fn add_item_visual_effect_0x0065d4a0_pops_the_item_then_the_vfx() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    assert!(call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]).is_empty());
    let effects = &w.get(boots).unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].script.ints, [77]);
}

/// ADDITEMVFX (0x0065D4A0): a failed pop (the `JZ` at 0x0065D504 to 0x0065D4D9) answers the error before any effect is
/// made.
#[test]
fn add_item_visual_effect_0x0065d4a0_fails_without_its_integer_and_makes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    let ops = vec![
        Op::Const(O(boots)),
        Op::Action {
            command: ADD_ITEM_VISUAL_EFFECT,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(machine.run(&script, &mut f).is_err());
    assert!(w.get(boots).unwrap().effects.is_empty());
    assert!(w.visuals.shown().is_empty());
}

/// ADDITEMVFX (0x0065D4A0): `CGameEffect(4)` (0x0065D524), duration type 3 written to +0x28 (0x0065D53B).
#[test]
fn add_item_visual_effect_0x0065d4a0_makes_a_permanent_visual_effect() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let item = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.add_item_visual_effect(item, 5);
    let e = &f.world.get(item).unwrap().effects[0];
    assert_eq!(
        (e.kind, e.duration_type),
        (
            crate::game::effects::TYPE_VISUAL_EFFECT,
            crate::game::effects::DURATION_PERMANENT
        )
    );
}

/// ADDITEMVFX (0x0065D4A0): `SetInteger(0, vfx)` at 0x0065D54B, the row as given (not checked), into integer 0.
#[test]
fn add_item_visual_effect_0x0065d4a0_puts_the_vfx_in_integer_0() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let item = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.add_item_visual_effect(item, 123_456);
    f.add_item_visual_effect(item, -3);
    let ints: Vec<_> = f
        .world
        .get(item)
        .unwrap()
        .effects
        .iter()
        .map(|e| e.script.ints.clone())
        .collect();
    assert_eq!(ints, [vec![123_456], vec![-3]]);
}

/// ADDITEMVFX (0x0065D4A0): `SetCreatorFromObjectId(effect, item)` at 0x0065D556: the item is its effect's creator,
/// worn or not.
#[test]
fn add_item_visual_effect_0x0065d4a0_makes_the_item_its_creator() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let loose = made(&mut w, 2);
    let worn = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, worn, SLOT_MAIN, -1));
    f.add_item_visual_effect(loose, 1);
    f.add_item_visual_effect(worn, 2);
    assert_eq!(f.world.get(loose).unwrap().effects[0].creator, loose);
    let worn_effects = &f.world.get(worn).unwrap().effects;
    assert_eq!(worn_effects.last().unwrap().creator, worn);
    assert!(
        f.world
            .get(c)
            .unwrap()
            .effects
            .iter()
            .all(|e| e.kind != crate::game::effects::TYPE_VISUAL_EFFECT)
    );
}

/// ADDITEMVFX (0x0065D4A0): no object (`JZ` at 0x0065D572) or one whose slot 0x14 answers no item (`JZ` at 0x0065D57F):
/// the effect is deleted (0x0065D5AA), put on nothing, its visual not started.
#[test]
fn add_item_visual_effect_0x0065d4a0_does_nothing_for_what_is_no_item() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.world.visuals.forget_shown();
    f.add_item_visual_effect(c, 77);
    f.add_item_visual_effect(0xDEAD, 77);
    assert!(f.world.get(c).unwrap().effects.is_empty());
    assert!(f.world.visuals.shown().is_empty());
}

/// ADDITEMVFX (0x0065D4A0): an item worn in the active set (+0x4A8 not -1, the `JZ` at 0x0065D589 not taken) gives its
/// effect to its holder (`SEffectsHolder::AddEffect` 0x007A1A20 at 0x0065D58E): applied at once, its visual started, and
/// listed on the item.
#[test]
fn add_item_visual_effect_0x0065d4a0_applies_on_an_item_worn() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let worn = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, worn, SLOT_MAIN, -1));
    f.world.visuals.forget_shown();
    let before = f.world.get(worn).unwrap().effects.len();
    f.add_item_visual_effect(worn, 78);
    let effects = &f.world.get(worn).unwrap().effects;
    assert_eq!(effects.len(), before + 1);
    let e = effects.last().unwrap();
    assert_eq!(e.script.objects, [worn]);
    assert!(!e.invalid);
    assert_eq!(f.world.visuals.shown(), [(worn, e.id, 78)]);
}

/// ADDITEMVFX (0x0065D4A0): an item not equipped (+0x4A8 -1, the `JZ` at 0x0065D589 to 0x0065D595) has its effect only
/// listed in its record (`EffectList::AddEffect` 0x00A64900 on +0x158 at 0x0065D59B): not applied, no visual started.
#[test]
fn add_item_visual_effect_0x0065d4a0_only_stores_on_an_item_not_equipped() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = created(&mut w, &data, c, "boots.uti");
    w.visuals.forget_shown();
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let effects = &w.get(boots).unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert!(effects[0].script.objects.is_empty());
    assert!(w.visuals.shown().is_empty());
}

/// #39: item +0x158 is the item's ordinary effect record (effect_access.md, read 2026-10-29): AddItemVisualEffect on an
/// unequipped item stores the effect there, not started; the on-equip (0x006C16E0) replays the record through holder
/// slot 5 for a slot other than 0 to 2, before EQUIP; the unequip keeps it, so the next equip plays it again; the
/// removals and GetItemVisualEffectsIDs walk the one record.
#[test]
fn item_visual_effects_stored_replayed_on_equip_and_removed_by_id() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = boots[..] else { panic!("{boots:?}") };
    // Not equipped: stored in the record, not started.
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let e = w.get(boots).unwrap().effects[0].clone();
    assert_eq!(
        (e.kind, e.duration_type, e.creator, e.script.ints.clone()),
        (4, 3, boots, vec![77])
    );
    assert!(e.script.objects.is_empty() && w.visuals.shown().is_empty());
    // GetItemVisualEffectsIDs: the record's type-4 ids (0x00673BE0); a creature's, none.
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]),
        [Value::array(0x40, vec![I(e.id)])]
    );
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(c)]),
        [Value::array(0x40, vec![])]
    );
    // Equipped in a slot other than the weapons': the record replayed, the item the effect's holder.
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]);
    assert_eq!(w.get(boots).unwrap().effects.len(), 1);
    assert_eq!(w.get(boots).unwrap().effects[0].script.objects, [boots]);
    assert_eq!(w.visuals.shown(), [(boots, e.id, 77)]);
    // Unequipped: kept; equipped again: played again.
    w.visuals.forget_shown();
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert_eq!(w.get(boots).unwrap().effects.len(), 1);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]);
    assert_eq!(w.visuals.shown(), [(boots, e.id, 77)]);
    // Equipped: a new one on it at once, permanent, the item its creator and holder; listed with the first.
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    let e2 = w.get(boots).unwrap().effects[1].clone();
    assert_eq!(
        (e2.kind, e2.duration_type, e2.creator, e2.script.objects[0]),
        (4, 3, boots, boots)
    );
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]),
        [Value::array(0x40, vec![I(e.id), I(e2.id)])]
    );
    // Removed by its id, not by its row.
    call(&mut w, &data, c, REMOVE_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    assert_eq!(w.get(boots).unwrap().effects.len(), 2);
    call(&mut w, &data, c, REMOVE_ITEM_VISUAL_EFFECT, &[O(boots), I(e2.id)]);
    assert_eq!(w.get(boots).unwrap().effects.len(), 1);
    // RemoveAllItemVisualEffects: the stored one goes too (the one record).
    call(&mut w, &data, c, REMOVE_ALL_ITEM_VISUAL_EFFECTS, &[O(boots)]);
    assert!(w.get(boots).unwrap().effects.is_empty());
    // Not an item: nothing.
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(c), I(77)]);
    assert!(w.get(c).unwrap().effects.is_empty());
}

#[test]
fn stacks_hands_and_material() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    // 250 arrows: stacks of 99, 99 and 52; two swords: two items.
    let arrows = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("arrows"), O(c), I(250), s("quiver"), I(0), I(1)],
    );
    let [O(arrows)] = arrows[..] else { panic!() };
    // The id pushed is the last stack made (VectorBackOrDefault 0x0066DF50 at 0x0067385E), the 52.
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(52)]);
    assert_eq!(
        call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("quiver")]),
        [I(250)]
    );
    call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(2), s(""), I(0), I(0)],
    );
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("sword")]), [I(2)]);
    let sword = call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(c), s("sword")]);
    let [O(sword)] = sword[..] else { panic!() };
    assert_eq!(call(&mut w, &data, c, IS_ITEM_DROPPABLE, &[O(sword)]), [I(0)]);
    // Sword and shield; a greatsword clears the shield into the backpack.
    let shield = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("shield"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(shield)] = shield[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(sword), I(0), I(-1)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(shield), I(1), I(-1)]);
    assert_eq!(w.get(c).unwrap().equipped.len(), 2);
    let great = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("greatsword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(great)] = great[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(great), I(0), I(-1)]);
    let o = w.get(c).unwrap();
    assert_eq!(o.equipped.values().copied().collect::<Vec<_>>(), [great]);
    assert!(o.inventory.contains(&sword) && o.inventory.contains(&shield));
    // The shield's defense: 5 × leather's (0, counted as 1); a second set holds the sword.
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(shield), I(1), I(-1)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&0), None);
    let defense = |w: &World| crate::game::combat::property(w.get(c).unwrap(), 10, crate::world::properties::MODIFIER);
    assert_eq!(defense(&w), 5.0);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(sword), I(0), I(1)]);
    assert_eq!(w.get(c).unwrap().weapon_sets.get(&(1, 0)), Some(&sword));
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_IN_EQUIP_SLOT, &[I(0), O(c), I(1)]),
        [O(sword)]
    );
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_IN_EQUIP_SLOT, &[I(0), O(c), I(-1)]),
        [O(OBJECT_INVALID)]
    );
    // Switched to set 1: the sword in hand, the shield waiting in set 0, its defense off.
    call(&mut w, &data, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_IN_EQUIP_SLOT, &[I(0), O(c), I(-1)]),
        [O(sword)]
    );
    assert_eq!(w.get(c).unwrap().weapon_sets.get(&(0, 1)), Some(&shield));
    assert_eq!(defense(&w), 0.0);
    // The boots' material changed while worn: leather's armour off, iron-less's on.
    let boots = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = boots[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(82)]);
    assert!((armour(&w, c) - 0.75).abs() < 1e-6);
    // RemoveItemsByTag: 100 arrows, one stack and one from the next.
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("quiver"), I(100)]);
    assert_eq!(
        call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("quiver")]),
        [I(150)]
    );
    // Moved to a chest, all of the backpack.
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    call(&mut w, &data, c, MOVE_ALL_ITEMS, &[O(c), O(chest)]);
    assert!(w.get(c).unwrap().inventory.is_empty());
    let in_chest = call(
        &mut w,
        &data,
        c,
        GET_ITEMS_IN_INVENTORY,
        &[O(chest), I(1), I(0), s(""), I(0)],
    );
    let [Value::Array(_, in_chest)] = &in_chest[..] else {
        panic!()
    };
    assert_eq!(in_chest.len(), 4); // two arrow stacks, the second sword and the greatsword
}

#[test]
fn stack_sizes_ratings_and_abilities() {
    // items.md: a non-stacking item's stack and maximum are 1; SetItemStackSize clamps to 0..
    // StackSize, a non-stacking item unchanged, 0 or less destroying the stack.
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(sword)] = sword[..] else { panic!() };
    let arrows = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("arrows"), O(c), I(40), s(""), I(0), I(1)],
    );
    let [O(arrows)] = arrows[..] else { panic!() };
    assert_eq!(call(&mut w, &data, c, GET_MAX_ITEM_STACK_SIZE, &[O(sword)]), [I(1)]);
    assert_eq!(call(&mut w, &data, c, GET_MAX_ITEM_STACK_SIZE, &[O(arrows)]), [I(99)]);
    call(&mut w, &data, c, SET_ITEM_STACK_SIZE, &[O(sword), I(5)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(sword)]), [I(1)]);
    call(&mut w, &data, c, SET_ITEM_STACK_SIZE, &[O(arrows), I(500)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(99)]);
    // A creature is no item: 0.
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(c)]), [I(0)]);
    call(&mut w, &data, c, SET_ITEM_STACK_SIZE, &[O(arrows), I(-3)]);
    // Slot 0x198 with 0 (`CCItem::ForScript_DestroyObject` 0x00752C90): out of the pack now, gone with its event 0xB.
    assert!(!w.get(c).unwrap().inventory.contains(&arrows));
    w.destroy_due();
    assert!(w.get(arrows).is_none());
    // GetItemAttackRating: bitm_base's CombatRating.
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(sword)]), [F(2.0)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(c)]), [F(0.0)]);
    // SetItemAbilityId: the ability set, two of its three arguments taken (the exe leaves nPower).
    assert_eq!(
        call(&mut w, &data, c, SET_ITEM_ABILITY_ID, &[O(sword), I(300), I(1)]),
        [I(1)]
    );
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ABILITY_ID, &[O(sword)]), [I(300)]);
}

#[test]
fn removed_counted_found_and_moved() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let arrows = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("arrows"), O(c), I(30), s("x"), I(0), I(1)],
    );
    let [O(arrows)] = arrows[..] else { panic!() };
    // RemoveItem with 0 takes the whole stack, with 10 of 30 splits.
    call(&mut w, &data, c, REMOVE_ITEM, &[O(arrows), I(10)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(20)]);
    // The split's copy is taken, and its holder, outside the party, is told nothing (`CCCreature::OnItemRemoved` 0x006A2FA0).
    let removed: Vec<u32> = w
        .pending_events()
        .into_iter()
        .filter(|(to, q)| *to == c && q.event.kind == EVENT_INVENTORY_REMOVED)
        .map(|(_, q)| q.event.objects[0])
        .collect();
    assert!(removed.is_empty());
    call(&mut w, &data, c, REMOVE_ITEM, &[O(arrows), I(0)]);
    assert!(w.get(arrows).is_none());
    // Two swords tagged "x", one worn: counted 1 each; GetItemPossessedBy finds the
    // backpack's first.
    let worn = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s("x"), I(0), I(1)],
    );
    let [O(worn)] = worn[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(worn), I(0), I(-1)]);
    let carried = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s("x"), I(0), I(1)],
    );
    let [O(carried)] = carried[..] else { panic!() };
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("x")]), [I(2)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(c), s("x")]),
        [O(carried)]
    );
    // RemoveItemsByTag with no count leaves the worn one; with a count it takes it.
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(-1)]);
    assert!(gone(&w, carried));
    assert!(!gone(&w, worn));
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(1)]);
    assert!(gone(&w, worn));
    // MoveItem takes the item from wherever it is, the source only a possessor; not from
    // an item or to one.
    let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let sword = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(sword)] = sword[..] else { panic!() };
    call(&mut w, &data, c, MOVE_ITEM, &[O(sword), O(chest), O(sword)]);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, c);
    call(&mut w, &data, c, MOVE_ITEM, &[O(other), O(chest), O(sword)]);
    assert!(w.get(chest).unwrap().inventory.contains(&sword));
    assert!(w.get(c).unwrap().inventory.is_empty());
    // SetMaxInventorySize: 1 to 125; a creature outside the pool sets its own backpack's, OBJECT_INVALID
    // the controlled creature's (0x0066C394), here the hero's, the party's; not for a placeable.
    let hero = w.hero();
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(500), O(c)]);
    assert_eq!((w.max_slots(c), w.max_slots(hero)), (125, 96));
    w.party_state.selection.put(&[hero]);
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(-4), O(OBJECT_INVALID)]);
    assert_eq!((w.max_slots(c), w.max_slots(hero)), (125, 1));
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(60), O(chest)]);
    assert_eq!(w.max_slots(chest), 96);
}

/// A pool member's items listed (GetItemsInInventory, option 0 the backpack, 2 the equipment).
fn listed(w: &mut World, data: &Tables, of: u32, option: i32) -> Vec<Value> {
    let v = call(
        w,
        data,
        of,
        GET_ITEMS_IN_INVENTORY,
        &[O(of), I(option), I(0), s(""), I(0)],
    );
    let [Value::Array(_, items)] = &v[..] else {
        panic!("{v:?}")
    };
    items.to_vec()
}

/// GetItemsInInventory (0x00672410): a tag is matched exactly (case too); bIgnorePlotItems lists the backpack
/// location alone, so a plot item is left out; a placeable's items are listed by the tag alone, whatever the base
/// type and option asked for.
#[test]
fn items_in_inventory_filters_as_the_exe_does() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let make = |w: &mut World, who: u32, what: &str, tag: &str| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(who), I(1), s(tag), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    let (robe, sword, in_chest) = (
        make(&mut w, c, "robe", "Bag"),
        make(&mut w, c, "sword", "bag"),
        make(&mut w, chest, "robe", "Bag"),
    );
    w.get_mut(sword).unwrap().item.as_mut().unwrap().plot = true;
    let list = |w: &mut World, of: u32, option: i32, base: i32, tag: &str, plot: i32| {
        let v = call(
            w,
            &data,
            c,
            GET_ITEMS_IN_INVENTORY,
            &[O(of), I(option), I(base), s(tag), I(plot)],
        );
        let [Value::Array(_, items)] = &v[..] else {
            panic!("{v:?}")
        };
        items.to_vec()
    };
    assert_eq!(list(&mut w, c, 0, 0, "Bag", 0), [O(robe)]);
    assert_eq!(list(&mut w, c, 0, 0, "", 0), [O(robe), O(sword)]);
    assert_eq!(list(&mut w, c, 0, 0, "", 1), [O(robe)]);
    let wrong_base = w.get(robe).unwrap().item.as_ref().unwrap().base_item + 1;
    assert_eq!(list(&mut w, chest, 2, wrong_base, "Bag", 1), [O(in_chest)]);
    let module = w.module();
    assert!(list(&mut w, module, 0, 0, "", 0).is_empty());
}

#[test]
fn a_follower_joining_the_pool_moves_its_pack_and_money_into_the_partys() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, f) = (w.hero(), creature(&mut w));
    let make = |w: &mut World, who: u32, what: &str| {
        let v = call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    let (mine, spare) = (make(&mut w, hero, "robe"), make(&mut w, f, "shield"));
    let plot = make(&mut w, f, "sword");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    call(&mut w, &data, hero, SET_CREATURE_MONEY, &[I(7500), O(hero), I(0)]);
    call(&mut w, &data, hero, SET_CREATURE_MONEY, &[I(40), O(f), I(0)]);
    // Outside the pool, its own pack and purse: the hero does not see them.
    assert_eq!(
        (w.get(f).unwrap().inventory.clone(), w.backpack(hero)),
        (vec![spare, plot], &[mine][..])
    );
    assert_eq!(call(&mut w, &data, hero, GET_CREATURE_MONEY, &[O(hero)]), [I(7500)]);
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
    // Joined: its pack in the party's, its money in the purse, its own Inventory empty.
    let party = w.party();
    assert!(w.get(f).unwrap().inventory.is_empty() && w.get(hero).unwrap().inventory.is_empty());
    assert_eq!(w.get(party).unwrap().inventory, [mine, spare, plot]);
    assert_eq!(w.get(spare).unwrap().item.as_ref().unwrap().owner, party);
    assert_eq!(w.get(party).unwrap().state["money"], 7540);
    assert!(!w.get(f).unwrap().state.contains_key("money"));
    assert_eq!(call(&mut w, &data, hero, GET_CREATURE_MONEY, &[O(f)]), [I(7540)]);
    // Leaving the pool leaves everything with the party (0x006A29A0: a new empty Inventory).
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(0)]);
    assert_eq!(w.backpack(hero), [mine, spare, plot]);
    assert!(w.backpack(f).is_empty());
    assert_eq!(call(&mut w, &data, hero, GET_CREATURE_MONEY, &[O(f)]), [I(0)]);
}

#[test]
fn an_inventory_lists_its_backpack_before_its_plot_items() {
    // The `Inventory` lists its backpack, then its plot items (slot 3 0x00740430): an item put in afterwards, as a restore
    // does, goes before the plot items, not after.
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let make = |w: &mut World, what: &str| {
        let v = call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(hero), I(1), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    let plot = make(&mut w, "sword");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    let (a, b) = (make(&mut w, "robe"), make(&mut w, "shield"));
    assert_eq!(w.backpack(hero), [a, b, plot]);
}

#[test]
fn the_pool_join_merges_stacks_keeps_the_limit_and_events_go_to_the_party_and_the_controlled() {
    // The join's move (0x006A8C10, lib-agent-2-pinv-events.md): stacks merged, the slot limit kept,
    // what fits nowhere dropped with the old Inventory (deleted at 0x006A8CCF). The shared pack's events go
    // to the party object, then to the controlled creature (0x006313A0).
    let data = Tables::new();
    let mut w = World::default();
    let (hero, f, party) = (w.hero(), creature(&mut w), w.party());
    let make = |w: &mut World, who: u32, what: &str, n: i32| {
        let v = call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(who), I(n), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    let quiver = make(&mut w, hero, "arrows", 5);
    let (theirs, a, b) = (
        make(&mut w, f, "arrows", 3),
        make(&mut w, f, "sword", 1),
        make(&mut w, f, "shield", 1),
    );
    // Room for one more entry: the arrows merge, the sword fits, the shield does not.
    w.get_mut(party)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, 2);
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
    assert_eq!(w.get(party).unwrap().inventory, [quiver, a]);
    assert_eq!(w.get(quiver).unwrap().item.as_ref().unwrap().stack, 8);
    assert!(w.get(theirs).is_none_or(|o| o.destroy_pending));
    assert!(
        w.get(f).unwrap().inventory.is_empty(),
        "the refused shield is in no list"
    );
    assert!(!w.get(party).unwrap().inventory.contains(&b));
}

#[test]
fn two_members_see_one_backpack_and_keep_their_own_equipment() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, f) = (w.hero(), creature(&mut w));
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(1)]);
    let give = |w: &mut World, who: u32, what: &str| {
        let v = call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    // Given to either member: the one backpack.
    let (robe, boots) = (give(&mut w, hero, "robe"), give(&mut w, f, "boots"));
    assert_eq!(listed(&mut w, &data, hero, 0), [O(robe), O(boots)]);
    assert_eq!(listed(&mut w, &data, f, 0), [O(robe), O(boots)]);
    assert_eq!(
        call(&mut w, &data, hero, COUNT_ITEMS_BY_TAG, &[O(f), s("robe")]),
        [I(1)]
    );
    assert_eq!(
        call(&mut w, &data, hero, GET_ITEM_POSSESSED_BY, &[O(f), s("robe")]),
        [O(robe)]
    );
    assert_eq!(
        call(&mut w, &data, hero, GET_ITEM_POSSESSED_BY, &[O(hero), s("boots")]),
        [O(boots)]
    );
    let party = w.party();
    assert_eq!(
        call(&mut w, &data, hero, GET_ITEM_POSSESSED_BY, &[O(party), s("boots")]),
        [O(boots)]
    );
    // The follower wears the boots: off the shared backpack, in its own equipment only.
    assert_eq!(
        call(&mut w, &data, hero, EQUIP_ITEM, &[O(f), O(boots), I(6), I(-1)]),
        [I(1)]
    );
    assert_eq!(listed(&mut w, &data, hero, 0), [O(robe)]);
    assert_eq!(listed(&mut w, &data, f, 0), [O(robe)]);
    assert_eq!(listed(&mut w, &data, f, 2), [O(boots)]);
    assert!(listed(&mut w, &data, hero, 2).is_empty());
    // CountItemsByTag adds the creature's own equipment to the party's backpack.
    assert_eq!(
        call(&mut w, &data, hero, COUNT_ITEMS_BY_TAG, &[O(f), s("boots")]),
        [I(1)]
    );
    assert_eq!(
        call(&mut w, &data, hero, COUNT_ITEMS_BY_TAG, &[O(hero), s("boots")]),
        [I(0)]
    );
    // Unequipped, it goes back to the shared one; the size is shared too.
    call(&mut w, &data, hero, UNEQUIP_ITEM, &[O(f), O(boots)]);
    assert_eq!(listed(&mut w, &data, hero, 0), [O(robe), O(boots)]);
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(40), O(f)]);
    assert_eq!(call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(hero)]), [I(40)]);
    // OBJECT_INVALID is the controlled creature (0x0066C2D5), here the follower: the shared size.
    w.party_state.selection.put(&[f]);
    assert_eq!(
        call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]),
        [I(40)]
    );
    // MoveItem to the other member: already in the one inventory, nothing moves.
    call(&mut w, &data, hero, MOVE_ITEM, &[O(hero), O(f), O(robe)]);
    assert_eq!(listed(&mut w, &data, f, 0), [O(robe), O(boots)]);
}

#[test]
fn stored_in_a_chest_and_restored() {
    // inventory.md: the party's backpack, not its plot items or what is worn, into a chest;
    // a follower's equipment, every set's, with its slots; each restored where it was.
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let follower = creature(&mut w);
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let make = |w: &mut World, who: u32, what: &str| {
        let v = call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r(what), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!() };
        i
    };
    let carried = make(&mut w, follower, "sword");
    let plot = make(&mut w, hero, "robe");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    let worn = make(&mut w, follower, "greatsword");
    call(&mut w, &data, hero, EQUIP_ITEM, &[O(follower), O(worn), I(0), I(-1)]);
    let spare = make(&mut w, follower, "shield");
    call(&mut w, &data, hero, EQUIP_ITEM, &[O(follower), O(spare), I(1), I(1)]);
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    // One party backpack: the hero's, the follower's and the party's are the same list.
    let held = |w: &World, o: u32| w.backpack(o).to_vec();
    assert_eq!(held(&w, chest), [carried]);
    assert_eq!(held(&w, hero), [plot]);
    assert_eq!(held(&w, follower), [plot]);
    assert_eq!(held(&w, w.party()), [plot]);
    assert_eq!(w.get(chest).unwrap().state["interactive"], 1);
    call(&mut w, &data, hero, STORE_FOLLOWER_INVENTORY, &[O(follower), O(chest)]);
    assert_eq!(held(&w, chest).len(), 3);
    assert!(w.get(follower).unwrap().equipped.is_empty() && w.get(follower).unwrap().weapon_sets.is_empty());
    // The party's back into the hero's backpack (the party's); the follower's back to its
    // slots, each set's.
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert!(held(&w, hero).contains(&carried));
    call(
        &mut w,
        &data,
        hero,
        RESTORE_FOLLOWER_INVENTORY,
        &[O(follower), O(chest)],
    );
    assert_eq!(w.get(follower).unwrap().equipped.get(&0), Some(&worn));
    assert_eq!(w.get(follower).unwrap().weapon_sets.get(&(1, 1)), Some(&spare));
    assert!(held(&w, chest).is_empty());
}

/// A world with the item tables, the hero and a chest (a placeable).
fn store_party_fixture() -> (World, Tables, u32, u32) {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    (w, data, hero, chest)
}

/// One item of the template `what` made on `to` (CreateItemOnObject), its id.
fn give(w: &mut World, data: &Tables, to: u32, what: &str) -> u32 {
    let caller = w.hero();
    let v = call(
        w,
        data,
        caller,
        CREATE_ITEM_ON_OBJECT,
        &[r(what), O(to), I(1), s(""), I(0), I(1)],
    );
    let [O(i)] = v[..] else { panic!() };
    i
}

/// The handler (0x00665CF0): an object GetPlaceableById (0x005D5B40) answers null for (JZ at 0x00665D35) gets no call:
/// nothing noted, nothing moved, nothing made interactive.
#[test]
fn store_party_inventory_0x00638d10_does_nothing_for_an_object_not_a_placeable() {
    let (mut w, data, hero, _) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    let other = creature(&mut w);
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(other)]);
    assert_eq!(w.backpack(w.party()).to_vec(), [sword]);
    assert!(w.party_state.stored_items.is_empty());
    assert_eq!(w.get(other).unwrap().state.get("interactive"), None);
}

/// MoveAllItems (0x00762E90, CALL at 0x00638E52) from the party Inventory's Backpack (+0x20C, +0x8) into the
/// placeable's (+0x678): every item there is the chest's, the party's backpack left empty.
#[test]
fn store_party_inventory_0x00638d10_moves_the_backpack_into_the_placeable() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    let shield = give(&mut w, &data, hero, "shield");
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    let mut held = w.backpack(chest).to_vec();
    held.sort_unstable();
    let mut want = vec![sword, shield];
    want.sort_unstable();
    assert_eq!(held, want);
    assert!(w.backpack(w.party()).is_empty());
    assert!(w.backpack(hero).is_empty());
}

/// Each item walked is noted in the party's map (+0x434, operator[] at 0x00638DE6) as {party (+4), 0, 0}
/// (0x00638DF5..0x00638DFC); operator[] answers the entry already there, so an old note is overwritten.
#[test]
fn store_party_inventory_0x00638d10_notes_each_item_as_the_partys_overwriting_an_old_note() {
    use crate::game::party::stored_items::StoredItem;
    let (mut w, data, hero, chest) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    let shield = give(&mut w, &data, hero, "shield");
    let follower = creature(&mut w);
    w.party_state.stored_items.insert(
        shield,
        StoredItem {
            owner: follower,
            slot: 3,
            weapon_set: 1,
        },
    );
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    let party = w.party();
    let noted = StoredItem {
        owner: party,
        slot: 0,
        weapon_set: 0,
    };
    assert_eq!(w.party_state.stored_items.get(&sword), Some(&noted));
    assert_eq!(w.party_state.stored_items.get(&shield), Some(&noted));
    assert_eq!(w.party_state.stored_items.len(), 2);
}

/// A plot item is kept in the Inventory's PlotItems (+0x18, `Inventory::FindLocationFor` 0x0073F710), not the Backpack
/// (+0x8) this walks and moves: it stays with the party and gets no note.
#[test]
fn store_party_inventory_0x00638d10_leaves_a_plot_item_unmoved_and_unnoted() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    let plot = give(&mut w, &data, hero, "robe");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.backpack(chest).to_vec(), [sword]);
    assert_eq!(w.backpack(w.party()).to_vec(), [plot]);
    assert!(!w.party_state.stored_items.contains_key(&plot));
    assert!(w.party_state.stored_items.contains_key(&sword));
}

/// What a member wears is its Equipment, another location than the Backpack walked: it stays worn, unnoted.
#[test]
fn store_party_inventory_0x00638d10_leaves_what_is_worn() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let worn = give(&mut w, &data, hero, "greatsword");
    call(&mut w, &data, hero, EQUIP_ITEM, &[O(hero), O(worn), I(0), I(-1)]);
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.get(hero).unwrap().equipped.get(&0), Some(&worn));
    assert!(w.backpack(chest).is_empty());
    assert!(w.party_state.stored_items.is_empty());
}

/// g_inventoryFlags is ORed with 0x100 around the move (0x00638E2E..0x00638E37) and put back as it was (0x00638E8A).
#[test]
fn store_party_inventory_0x00638d10_restores_the_inventory_flags() {
    let (mut w, data, hero, chest) = store_party_fixture();
    give(&mut w, &data, hero, "sword");
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.inventory_flags, NO_ALERT);
    assert_eq!(w.inventory_flags & NO_WRAPPER_CHECK, 0);
}

/// `SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00638E85) runs whatever was moved, an empty backpack too.
#[test]
fn store_party_inventory_0x00638d10_makes_the_placeable_interactive_with_an_empty_backpack() {
    let (mut w, data, hero, chest) = store_party_fixture();
    w.get_mut(chest).unwrap().state.insert("interactive", 0);
    call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.get(chest).unwrap().state.get("interactive"), Some(&1));
    assert!(w.backpack(chest).is_empty());
}

/// The handler (0x00665CF0) pops the one object (StackPopObject at 0x00665D03) and returns 0 (0x00665D43) with nothing
/// pushed, whether the store ran or not.
#[test]
fn store_party_inventory_0x00665cf0_pops_one_object_and_pushes_nothing() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    assert!(call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]).is_empty());
    assert_eq!(w.backpack(chest).to_vec(), [sword]);
    let other = creature(&mut w);
    assert!(call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(other)]).is_empty());
}

/// OBJECT_INVALID and an item are no placeable to `GetPlaceableById` (0x005D5B40, the type byte at 0x005D5B6F): the
/// JZ at 0x00665D39 skips ForScript_StorePartyInventory, so the backpack stays and nothing is noted.
#[test]
fn store_party_inventory_0x00665cf0_does_nothing_for_no_object_or_an_item() {
    let (mut w, data, hero, _) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    let shield = give(&mut w, &data, hero, "shield");
    let mut want = vec![sword, shield];
    want.sort_unstable();
    for target in [OBJECT_INVALID, shield] {
        call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(target)]);
        let mut held = w.backpack(w.party()).to_vec();
        held.sort_unstable();
        assert_eq!(held, want);
        assert!(w.party_state.stored_items.is_empty());
    }
    assert_eq!(w.get(shield).unwrap().state.get("interactive"), None);
}

/// A failed pop (StackPopObject 0x00A2F6D0 answering 0) fails the command with 0xFFFFFD81 (0x00665D0C) before anything:
/// the backpack stays, the chest gets nothing and is not made interactive.
#[test]
fn store_party_inventory_0x00665cf0_fails_on_a_failed_pop_and_touches_nothing() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let sword = give(&mut w, &data, hero, "sword");
    w.get_mut(chest).unwrap().state.insert("interactive", 0);
    let ops = vec![
        Op::Const(I(5)),
        Op::Action {
            command: STORE_PARTY_INVENTORY,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(machine.run(&script, &mut f).is_err());
    assert_eq!(w.backpack(w.party()).to_vec(), [sword]);
    assert!(w.backpack(chest).is_empty());
    assert!(w.party_state.stored_items.is_empty());
    assert_eq!(w.get(chest).unwrap().state.get("interactive"), Some(&0));
}

/// A follower (`rigged`) wearing a sword in the main hand of its active set and a shield in set 1's off hand, its backpack
/// holding a third item, and a chest; the ids (follower, chest, worn, stored, carried).
fn store_follower_fixture(data: &Tables) -> (World, u32, u32, u32, u32, u32) {
    let (mut w, c) = rigged(data);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let worn = made(&mut w, 2);
    let stored = made(&mut w, 6);
    let carried = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(data);
    assert!(f.equip(c, worn, SLOT_MAIN, -1));
    assert!(f.equip(c, stored, SLOT_OFFHAND, 1));
    f.put_in(c, carried);
    (w, c, chest, worn, stored, carried)
}

/// The handler (0x00665D50) calls 0x00638EB0 only for a creature (GetCreatureById 0x005D58C0, JZ at 0x00665DCC) and a
/// placeable (GetPlaceableById 0x005D5B40, JZ at 0x00665DD0): otherwise nothing is noted, moved or made interactive.
#[test]
fn store_follower_inventory_0x00638eb0_does_nothing_without_a_creature_and_a_placeable() {
    let data = Tables::new();
    let (mut w, c, chest, worn, _, _) = store_follower_fixture(&data);
    let other = creature(&mut w);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(other)]);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(chest), O(chest)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&worn));
    assert!(w.backpack(chest).is_empty());
    assert!(w.party_state.stored_items.is_empty());
    assert_eq!(w.get(chest).unwrap().state.get("interactive"), None);
    assert_eq!(w.get(other).unwrap().state.get("interactive"), None);
}

/// The follower is popped first (to GetCreatureById at 0x00665DAF), the chest second (to GetPlaceableById at 0x00665DC1):
/// the two given the other way round store nothing.
#[test]
fn store_follower_inventory_0x00665d50_pops_the_follower_then_the_chest() {
    let data = Tables::new();
    let (mut w, c, chest, worn, _, _) = store_follower_fixture(&data);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(chest), O(c)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&worn));
    assert!(w.backpack(chest).is_empty());
    assert!(w.party_state.stored_items.is_empty());
    assert_eq!(w.get(chest).unwrap().state.get("interactive"), None);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert!(w.backpack(chest).contains(&worn));
}

/// A store is no placeable (GetPlaceableById 0x005D5B40 answers 0, JZ at 0x00665DD0): nothing is stored into it.
#[test]
fn store_follower_inventory_0x00665d50_stores_nothing_into_a_store() {
    let data = Tables::new();
    let (mut w, c, _, worn, stored, _) = store_follower_fixture(&data);
    let shop = w.add(ObjectType::Store, "shop", "shop", w.module(), Vec3::ZERO);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(shop)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&worn));
    assert!(w.get(c).unwrap().weapon_sets.values().any(|&i| i == stored));
    assert!(w.backpack(shop).is_empty());
    assert!(w.party_state.stored_items.is_empty());
}

/// The handler returns 0 with nothing pushed (XOR EAX,EAX at 0x00665DDC), whether it stored or not.
#[test]
fn store_follower_inventory_0x00665d50_pushes_nothing() {
    let data = Tables::new();
    let (mut w, c, chest, _, _, _) = store_follower_fixture(&data);
    assert!(call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(chest), O(chest)]).is_empty());
    assert!(call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]).is_empty());
}

/// MoveAllItems (0x00762E90, CALL at 0x00639017) of the follower's Equipment (+0xBE0), whose iterator (0x00797510) walks the
/// live slots and both sets' storage: the worn item and the other set's both go into the chest, the follower wears nothing.
#[test]
fn store_follower_inventory_0x00638eb0_moves_every_sets_equipment_into_the_placeable() {
    let data = Tables::new();
    let (mut w, c, chest, worn, stored, _) = store_follower_fixture(&data);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    let mut held = w.backpack(chest).to_vec();
    held.sort_unstable();
    let mut want = vec![worn, stored];
    want.sort_unstable();
    assert_eq!(held, want);
    let o = w.get(c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
}

/// Each item noted in the party's map (+0x434, operator[] at 0x00638F9E) with the follower (Attribute::Get of +4 at
/// 0x00638FAF) and the slot and set the iterator gives (0x00638FB4..0x00638FC1); an old note for the item is overwritten.
#[test]
fn store_follower_inventory_0x00638eb0_notes_each_item_with_the_follower_its_slot_and_set() {
    use crate::game::party::stored_items::StoredItem;
    let data = Tables::new();
    let (mut w, c, chest, worn, stored, _) = store_follower_fixture(&data);
    let party = w.party();
    w.party_state.stored_items.insert(
        stored,
        StoredItem {
            owner: party,
            slot: 0,
            weapon_set: 0,
        },
    );
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(
        w.party_state.stored_items.get(&stored),
        Some(&StoredItem {
            owner: c,
            slot: SLOT_OFFHAND as u32,
            weapon_set: 1,
        })
    );
    let live = w.party_state.stored_items.get(&worn).copied().unwrap();
    assert_eq!((live.owner, live.slot), (c, SLOT_MAIN as u32));
    assert_eq!(w.party_state.stored_items.len(), 2);
}

/// The backpack (+0xBF0) is not the Equipment walked here: what it holds stays, unnoted.
#[test]
fn store_follower_inventory_0x00638eb0_leaves_the_backpack() {
    let data = Tables::new();
    let (mut w, c, chest, _, _, carried) = store_follower_fixture(&data);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(w.backpack(c).to_vec(), [carried]);
    assert!(!w.backpack(chest).contains(&carried));
    assert!(!w.party_state.stored_items.contains_key(&carried));
}

/// g_inventoryFlags is ORed with 0x100 around the move (0x00638FEC..0x00638FFC) and put back as it was (0x00639048).
#[test]
fn store_follower_inventory_0x00638eb0_restores_the_inventory_flags() {
    let data = Tables::new();
    let (mut w, c, chest, _, _, _) = store_follower_fixture(&data);
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(w.inventory_flags, NO_ALERT);
    assert_eq!(w.inventory_flags & NO_WRAPPER_CHECK, 0);
}

/// `SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00639043) runs whatever was moved, a follower wearing nothing too.
#[test]
fn store_follower_inventory_0x00638eb0_makes_the_placeable_interactive_with_nothing_worn() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    w.get_mut(chest).unwrap().state.insert("interactive", 0);
    call(&mut w, &data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(w.get(chest).unwrap().state.get("interactive"), Some(&1));
    assert!(w.backpack(chest).is_empty());
}

/// The hero's sword stored by StorePartyInventory into the chest, which then also holds an item put in it (no note) and one
/// noted as a creature's; the ids (sword, added, theirs, owner).
fn restore_party_fixture(w: &mut World, data: &Tables, chest: u32) -> (u32, u32, u32, u32) {
    use crate::game::party::stored_items::StoredItem;
    let hero = w.hero();
    let sword = give(w, data, hero, "sword");
    call(w, data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
    let added = give(w, data, chest, "shield");
    let theirs = give(w, data, chest, "greatsword");
    let owner = creature(w);
    w.party_state.stored_items.insert(
        theirs,
        StoredItem {
            owner,
            slot: 0,
            weapon_set: 0,
        },
    );
    (sword, added, theirs, owner)
}

/// The handler (0x00665DF0) calls 0x00639070 only for a placeable (GetPlaceableById 0x005D5B40, JZ at 0x00665E39).
#[test]
fn restore_party_inventory_0x00639070_does_nothing_for_an_object_not_a_placeable() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let (sword, _, _, _) = restore_party_fixture(&mut w, &data, chest);
    let other = creature(&mut w);
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(other)]);
    assert!(w.backpack(chest).contains(&sword));
    assert!(w.backpack(w.party()).is_empty());
}

/// A store is no placeable (GetPlaceableById 0x005D5B40 answers 0, JZ at 0x00665E39): an item noted as the party's that it
/// holds stays in it, its note kept.
#[test]
fn restore_party_inventory_0x00665df0_restores_nothing_from_a_store() {
    use crate::game::party::stored_items::StoredItem;
    let (mut w, data, hero, _) = store_party_fixture();
    let shop = w.add(ObjectType::Store, "shop", "shop", w.module(), Vec3::ZERO);
    let sword = give(&mut w, &data, shop, "sword");
    let party = w.party();
    w.party_state.stored_items.insert(
        sword,
        StoredItem {
            owner: party,
            slot: 0,
            weapon_set: 0,
        },
    );
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(shop)]);
    assert!(w.backpack(shop).contains(&sword));
    assert!(w.backpack(party).is_empty());
    assert!(w.party_state.stored_items.contains_key(&sword));
}

/// The handler returns 0 with nothing pushed (XOR EAX,EAX at 0x00665E43), whether it restored or not.
#[test]
fn restore_party_inventory_0x00665df0_pushes_nothing() {
    let (mut w, data, hero, chest) = store_party_fixture();
    restore_party_fixture(&mut w, &data, chest);
    let other = creature(&mut w);
    assert!(call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(other)]).is_empty());
    assert!(call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]).is_empty());
}

/// An item of the chest (+0x678) whose note (+0x434, find at 0x0063914C) names the party (CMP at 0x0063919A) goes back into
/// the party's backpack (MoveItemToSlot 0x00762C40, CALL at 0x00639232).
#[test]
fn restore_party_inventory_0x00639070_moves_the_partys_noted_items_back() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let (sword, _, _, _) = restore_party_fixture(&mut w, &data, chest);
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.backpack(w.party()).to_vec(), [sword]);
    assert!(!w.backpack(chest).contains(&sword));
}

/// An item with no note (find answers end, JZ at 0x00639165), as one the player put in, stays in the chest.
#[test]
fn restore_party_inventory_0x00639070_leaves_an_unnoted_item() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let (_, added, _, _) = restore_party_fixture(&mut w, &data, chest);
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert!(w.backpack(chest).contains(&added));
    assert!(!w.backpack(w.party()).contains(&added));
}

/// An item noted with another owner (JNZ at 0x0063919C), a follower's stored equipment, stays in the chest, its note kept.
#[test]
fn restore_party_inventory_0x00639070_leaves_another_owners_item_and_its_note() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let (_, _, theirs, owner) = restore_party_fixture(&mut w, &data, chest);
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert!(w.backpack(chest).contains(&theirs));
    assert_eq!(w.party_state.stored_items.get(&theirs).map(|s| s.owner), Some(owner));
}

/// The move out of the chest is `CCPlaceable::OnItemRemoved` (0x0074FC60), which forgets the note (ForgetStoredItem
/// 0x00636250): an item moved back has none left.
#[test]
fn restore_party_inventory_0x00639070_forgets_each_moved_items_note() {
    let (mut w, data, hero, chest) = store_party_fixture();
    let (sword, _, theirs, _) = restore_party_fixture(&mut w, &data, chest);
    assert!(w.party_state.stored_items.contains_key(&sword));
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert!(!w.party_state.stored_items.contains_key(&sword));
    assert_eq!(w.party_state.stored_items.keys().copied().collect::<Vec<_>>(), [theirs]);
}

/// g_inventoryFlags is ORed with 0x100 around the moves (0x006391EE..0x006391FE) and put back as it was (0x00639267).
#[test]
fn restore_party_inventory_0x00639070_restores_the_inventory_flags() {
    let (mut w, data, hero, chest) = store_party_fixture();
    restore_party_fixture(&mut w, &data, chest);
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, hero, RESTORE_PARTY_INVENTORY, &[O(chest)]);
    assert_eq!(w.inventory_flags, NO_ALERT);
    assert_eq!(w.inventory_flags & NO_WRAPPER_CHECK, 0);
}

/// The follower of `store_follower_fixture` with its equipment stored by StoreFollowerInventory into the chest.
fn restore_follower_fixture(data: &Tables) -> (World, u32, u32, u32, u32) {
    let (mut w, c, chest, worn, stored, _) = store_follower_fixture(data);
    call(&mut w, data, c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    (w, c, chest, worn, stored)
}

/// The handler (0x00665E50) calls 0x00639290 only for a creature (GetCreatureById 0x005D58C0, JZ at 0x00665ECC) and a
/// placeable (GetPlaceableById 0x005D5B40, JZ at 0x00665ED0).
#[test]
fn restore_follower_inventory_0x00639290_does_nothing_without_a_creature_and_a_placeable() {
    let data = Tables::new();
    let (mut w, c, chest, worn, _) = restore_follower_fixture(&data);
    let other = creature(&mut w);
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(chest), O(chest)]);
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(other)]);
    assert!(w.backpack(chest).contains(&worn));
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert!(w.party_state.stored_items.contains_key(&worn));
}

/// The follower is popped first (to GetCreatureById at 0x00665EAF), the chest second (to GetPlaceableById at 0x00665EC1):
/// the two given the other way round restore nothing.
#[test]
fn restore_follower_inventory_0x00665e50_pops_the_follower_then_the_chest() {
    let data = Tables::new();
    let (mut w, c, chest, worn, _) = restore_follower_fixture(&data);
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(chest), O(c)]);
    assert!(w.backpack(chest).contains(&worn));
    assert!(w.get(c).unwrap().equipped.is_empty());
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&worn));
}

/// A store is no placeable (GetPlaceableById 0x005D5B40 answers 0, JZ at 0x00665ED0): an item noted with the follower
/// that a store holds stays in it, its note kept.
#[test]
fn restore_follower_inventory_0x00665e50_restores_nothing_from_a_store() {
    use crate::game::party::stored_items::StoredItem;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let shop = w.add(ObjectType::Store, "shop", "shop", w.module(), Vec3::ZERO);
    let sword = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.put_in(shop, sword);
    w.party_state.stored_items.insert(
        sword,
        StoredItem {
            owner: c,
            slot: SLOT_MAIN as u32,
            weapon_set: 0,
        },
    );
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(shop)]);
    assert!(w.backpack(shop).contains(&sword));
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert!(w.party_state.stored_items.contains_key(&sword));
}

/// The handler returns 0 with nothing pushed (XOR EAX,EAX at 0x00665EDC), whether it restored or not.
#[test]
fn restore_follower_inventory_0x00665e50_pushes_nothing() {
    let data = Tables::new();
    let (mut w, c, chest, _, _) = restore_follower_fixture(&data);
    assert!(call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(chest), O(chest)]).is_empty());
    assert!(call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]).is_empty());
}

/// Each item noted with the follower (CMP at 0x006393D4) goes back by MoveItemTo (0x00762990, CALL at 0x006394C8) to the
/// note's slot and set (0x00639492..0x006394BE): the worn one to its live slot, the other set's to that set.
#[test]
fn restore_follower_inventory_0x00639290_puts_each_item_back_in_its_slot_and_set() {
    let data = Tables::new();
    let (mut w, c, chest, worn, stored) = restore_follower_fixture(&data);
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    let o = w.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&worn));
    assert_eq!(o.weapon_sets.get(&(1, SLOT_OFFHAND)), Some(&stored));
    assert!(w.backpack(chest).is_empty());
}

/// An item with no note (JZ at 0x00639398) or one noted with another owner, the party (JNZ at 0x006393D6), stays in the
/// chest with its note.
#[test]
fn restore_follower_inventory_0x00639290_leaves_unnoted_and_other_owners_items() {
    use crate::game::party::stored_items::StoredItem;
    let data = Tables::new();
    let (mut w, c, chest, _, _) = restore_follower_fixture(&data);
    let added = give(&mut w, &data, chest, "shield");
    let partys = give(&mut w, &data, chest, "sword");
    let party = w.party();
    let note = StoredItem {
        owner: party,
        slot: 0,
        weapon_set: 0,
    };
    w.party_state.stored_items.insert(partys, note);
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    let mut held = w.backpack(chest).to_vec();
    held.sort_unstable();
    let mut want = vec![added, partys];
    want.sort_unstable();
    assert_eq!(held, want);
    assert_eq!(w.party_state.stored_items.get(&partys), Some(&note));
    assert!(!w.party_state.stored_items.contains_key(&added));
}

/// MoveItemTo's removal from the chest is `CCPlaceable::OnItemRemoved` (0x0074FC60), which forgets the note
/// (ForgetStoredItem 0x00636250): no note is left for what went back.
#[test]
fn restore_follower_inventory_0x00639290_forgets_each_restored_items_note() {
    let data = Tables::new();
    let (mut w, c, chest, worn, stored) = restore_follower_fixture(&data);
    assert!(w.party_state.stored_items.contains_key(&worn) && w.party_state.stored_items.contains_key(&stored));
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert!(w.party_state.stored_items.is_empty());
}

/// g_inventoryFlags | 0x100 around the moves (0x00639423..0x00639431) makes `CanAddChecked` (0x007611A0) answer true: an
/// item whose base item fits no slot still goes back to the slot noted; the flags are then put back (0x006394FB).
#[test]
fn restore_follower_inventory_0x00639290_puts_back_an_item_the_slot_would_refuse() {
    use crate::game::party::stored_items::StoredItem;
    let data = Tables::new();
    let (mut w, c, chest, worn, _) = restore_follower_fixture(&data);
    let set = w.party_state.stored_items[&worn].weapon_set;
    // Back where the sword was, an item of a base item no table row gives a slot.
    let odd = made(&mut w, 999);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(
            f.can_equip_item_in_slot(c, odd, SLOT_MAIN),
            crate::game::items::equipment::EQUIP_NO
        );
        f.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(odd, chest));
    }
    w.party_state.stored_items.remove(&worn);
    w.party_state.stored_items.insert(
        odd,
        StoredItem {
            owner: c,
            slot: SLOT_MAIN as u32,
            weapon_set: set,
        },
    );
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&odd));
    assert_eq!(w.inventory_flags, NO_ALERT);
}

#[test]
fn loaded_from_a_template() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let old = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(old)] = old[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(old), I(0), I(-1)]);
    // Without bReplaceInventory: the equipped sword destroyed, robe and boots worn, the
    // backpack left.
    call(&mut w, &data, c, LOAD_ITEMS_FROM_TEMPLATE, &[O(c), s("mage"), I(0)]);
    let o = w.get(c).unwrap();
    assert!(w.get(old).is_none());
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert!(o.inventory.is_empty());
    let robe = o.equipped[&4];
    assert_eq!(w.get(robe).unwrap().resref, "robe");
    assert_eq!(call(&mut w, &data, c, IS_ITEM_DROPPABLE, &[O(robe)]), [I(0)]);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    // Again, replacing: the old ones gone, the armour not counted twice, the sword carried.
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    give_template_items(&mut f, c, "mage.utc");
    let o = w.get(c).unwrap();
    assert!(w.get(robe).is_none());
    assert_eq!(o.equipped.len(), 2);
    assert_eq!(o.inventory.len(), 1);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    // The creature destroyed takes its items with it.
    let held: Vec<u32> = o.equipped.values().chain(&o.inventory).copied().collect();
    w.destroy(c);
    assert!(held.iter().all(|i| w.get(*i).is_none()));
}

/// `LOADITEMSFROMTEMPLATE` (0x0065D8A0) pops the creature, then the template, then the replace int (0x0065D8EA, 0x0065D912,
/// 0x0065D93E), loads the template's items onto that creature (CALL 0x006C1E30) and leaves nothing on the stack.
#[test]
fn load_items_from_template_0x0065d8a0_loads_onto_the_creature_popped_first_and_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let caller = creature(&mut w);
    assert!(
        call(
            &mut w,
            &data,
            caller,
            LOAD_ITEMS_FROM_TEMPLATE,
            &[O(c), s("mage"), I(0)]
        )
        .is_empty()
    );
    assert_eq!(w.get(c).unwrap().equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert!(w.get(caller).unwrap().equipped.is_empty());
    assert!(
        w.get(c).unwrap().inventory.is_empty(),
        "replace 0: the equipped list alone"
    );
}

/// Any replace int but 0 is true (`SETNZ` at 0x0065D964): the template's backpack list is loaded too.
#[test]
fn load_items_from_template_0x0065d8a0_any_nonzero_replace_loads_the_backpack() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, &data, c, LOAD_ITEMS_FROM_TEMPLATE, &[O(c), s("mage"), I(2)]);
    let o = w.get(c).unwrap();
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert_eq!(o.inventory.len(), 1);
    assert_eq!(w.get(o.inventory[0]).unwrap().resref, "sword");
}

/// An object that is not a creature (`GetCreatureById` null, `JZ` at 0x0065D959), or none, is given nothing and keeps what
/// it holds.
#[test]
fn load_items_from_template_0x0065d8a0_does_nothing_for_an_object_not_a_creature() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let kept = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots"), O(chest), I(1), s(""), I(0), I(1)],
    );
    let [O(kept)] = kept[..] else { panic!("{kept:?}") };
    for target in [chest, OBJECT_INVALID] {
        assert!(
            call(
                &mut w,
                &data,
                c,
                LOAD_ITEMS_FROM_TEMPLATE,
                &[O(target), s("mage"), I(1)]
            )
            .is_empty()
        );
    }
    let o = w.get(chest).unwrap();
    assert_eq!(o.inventory, [kept]);
    assert!(o.equipped.is_empty());
    assert!(w.get(c).unwrap().equipped.is_empty() && w.get(c).unwrap().inventory.is_empty());
}

/// An item of `base` tagged `tag` put in `c`'s pack.
fn packed_item(w: &mut World, data: &Tables, c: u32, base: i32, tag: &str) -> u32 {
    let i = made(w, base);
    w.get_mut(i).unwrap().tag = tag.into();
    let mut f = Functions::new(w);
    f.data = Some(data);
    f.put_in(c, i);
    i
}

/// `CCCreature::CountItemsByTag` (0x006A2EA0) adds the Inventory's count (+0x7B0, 0x006A2EB7) to the Equipment's (+0x7A0,
/// 0x006A2ECC): an item carried, one worn in the active set and one in the other set all count.
#[test]
fn count_items_by_tag_0x006a2ea0_counts_the_pack_and_every_sets_equipment() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(i)] = v[..] else { panic!("{v:?}") };
        i
    };
    let (_carried, worn, spare) = (make(&mut w), make(&mut w), make(&mut w));
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(worn), I(0), I(0)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(spare), I(0), I(1)]);
    assert_eq!(w.get(c).unwrap().inventory.len(), 1);
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("sword")]), [I(3)]);
}

/// An item of base 2 tagged `tag`, held by `c` (its holder set, in no list yet).
fn equipment_item(w: &mut World, c: u32, tag: &str) -> u32 {
    let i = made(w, 2);
    let o = w.get_mut(i).unwrap();
    o.tag = tag.into();
    o.item.as_mut().unwrap().owner = c;
    i
}

/// `EquipmentItemIteratorImpl::EquipmentItemIteratorImpl` (0x00797510): the Equipment is walked live slots first (+0x24,
/// 0x00797552), then weapon set 0's storage ([+0x48], 0x00797584), then set 1's ([+0x48]+0x20, 0x007975B2), whatever
/// the slot numbers. GetItemPossessedBy's first match in the equipment (`CCCreature::FindItemByTag` 0x006A2E7F) is so a worn
/// item before set 0's, and set 0's before set 1's.
#[test]
fn equipment_item_iterator_impl_0x00797510_walks_the_live_slots_then_set_0_then_set_1() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = equipment_item(&mut w, c, "x");
    let set0 = equipment_item(&mut w, c, "x");
    let set1 = equipment_item(&mut w, c, "x");
    {
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(5, worn);
        o.weapon_sets.insert((1, 0), set1);
        o.weapon_sets.insert((0, 1), set0);
    }
    let first = |w: &mut World| call(w, &data, c, GET_ITEM_POSSESSED_BY, &[O(c), s("x")]);
    assert_eq!(first(&mut w), [O(worn)], "the live slots first");
    w.get_mut(c).unwrap().equipped.clear();
    assert_eq!(first(&mut w), [O(set0)], "then set 0's storage");
    w.get_mut(c).unwrap().weapon_sets.remove(&(0, 1));
    assert_eq!(first(&mut w), [O(set1)], "then set 1's");
}

/// `EquipmentItemIteratorImpl` (0x00797510): a weapon set that does not exist (+0x48 null or short, JZ 0x00797561,
/// JBE 0x007975A0) is walked as the empty default set (0xC3897C) and adds nothing: with only worn items, the equipment
/// yields those alone.
#[test]
fn equipment_item_iterator_impl_0x00797510_adds_nothing_for_a_set_not_there() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let a = equipment_item(&mut w, c, "x");
    let b = equipment_item(&mut w, c, "x");
    {
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(0, a);
        o.equipped.insert(1, b);
        assert!(o.weapon_sets.is_empty(), "fixture: no stored set");
    }
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("x")]), [I(2)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(c), s("x")]), [O(a)]);
}

/// An item that stacks adds its stack (0x00761671); one that does not adds 1 whatever its stack field (0x0076167A).
#[test]
fn count_items_by_tag_0x006a2ea0_a_stack_counts_its_size_a_lone_item_one() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let arrows = packed_item(&mut w, &data, c, 27, "ammo");
    w.get_mut(arrows).unwrap().item.as_mut().unwrap().stack = 10;
    let sword = packed_item(&mut w, &data, c, 2, "blade");
    w.get_mut(sword).unwrap().item.as_mut().unwrap().stack = 4;
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("ammo")]), [I(10)]);
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("blade")]), [I(1)]);
}

/// The tag is compared exactly (`std::operator==` at 0x00761657): another case counts none.
#[test]
fn count_items_by_tag_0x006a2ea0_compares_the_tag_exactly() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    packed_item(&mut w, &data, c, 2, "blade");
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("BLADE")]), [I(0)]);
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("blade")]), [I(1)]);
}

/// `ScriptCommand::COUNTITEMSBYTAG` 0x00666210: an object that is no item possessor (`GetItemPossessorById` 0x005D5C20
/// null, the JZ at 0x006662A0) answers the 0 ESI was given at 0x00666267, here an area, an item and OBJECT_INVALID; one
/// int is pushed every time (StackPushInteger at 0x006662B9).
#[test]
fn script_command_countitemsbytag_0x00666210_answers_0_for_a_non_possessor_with_one_push() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = packed_item(&mut w, &data, c, 2, "blade");
    let area = w.get(c).unwrap().area;
    for o in [area, item, OBJECT_INVALID] {
        assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(o), s("blade")]), [I(0)]);
    }
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("blade")]), [I(1)]);
}

/// `ScriptCommand::COUNTITEMSBYTAG` 0x00666210: only the items holding the tag are summed (0x00761657); others held
/// beside them add nothing.
#[test]
fn script_command_countitemsbytag_0x00666210_leaves_out_items_of_another_tag() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    packed_item(&mut w, &data, c, 2, "blade");
    packed_item(&mut w, &data, c, 2, "blade");
    packed_item(&mut w, &data, c, 2, "other");
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("blade")]), [I(2)]);
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("none")]), [I(0)]);
}

/// The Inventory is walked by its own iterator (`Inventory::CreateIterator` 0x00740530, slot +0x5C): the Backpack and the
/// PlotItems, never the Money. A copper item with the tag is not counted; a plot item with it is.
#[test]
fn count_items_by_tag_0x006a2ea0_leaves_out_copper_and_counts_plot_items() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let copper = packed_item(&mut w, &data, c, crate::game::items::loot::COPPER, "coin");
    w.get_mut(copper).unwrap().item.as_mut().unwrap().stack = 50;
    let plot = packed_item(&mut w, &data, c, 2, "coin");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    assert!(w.get(c).unwrap().inventory.contains(&copper));
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("coin")]), [I(1)]);
}

/// `ItemPossessor::CountItemsByTag` 0x007630D0, the party's, a placeable's and a store's: its location counted by
/// `Backpack::CountByTag` (JMP 0x007615F0 at 0x007630EA), a stack that stacks by its size (0x00761671), a lone item 1
/// whatever its stack field (0x0076167A).
#[test]
fn count_items_by_tag_0x007630d0_counts_a_possessors_location_by_stack_or_one() {
    let data = Tables::new();
    for kind in [ObjectType::Party, ObjectType::Placeable, ObjectType::Store] {
        let mut w = World::default();
        let c = creature(&mut w);
        let holder = if kind == ObjectType::Party {
            w.party()
        } else {
            w.add(kind, "h", "h", w.module(), Vec3::ZERO)
        };
        let arrows = packed_item(&mut w, &data, holder, 27, "ammo");
        w.get_mut(arrows).unwrap().item.as_mut().unwrap().stack = 10;
        let sword = packed_item(&mut w, &data, holder, 2, "ammo");
        w.get_mut(sword).unwrap().item.as_mut().unwrap().stack = 4;
        packed_item(&mut w, &data, holder, 2, "other");
        assert!(
            w.get(holder).unwrap().inventory.contains(&sword),
            "fixture: the {kind:?} holds it"
        );
        assert_eq!(
            call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(holder), s("ammo")]),
            [I(11)],
            "{kind:?}: 10 for the stack, 1 for the lone item"
        );
    }
}

/// `ItemPossessor::CountItemsByTag` 0x007630D0 to `Backpack::CountByTag`: the tag compared exactly (`std::operator==` at
/// 0x00761657), so a tag differing in case counts none.
#[test]
fn count_items_by_tag_0x007630d0_compares_the_tag_exactly() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    packed_item(&mut w, &data, chest, 2, "blade");
    assert_eq!(
        call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(chest), s("BLADE")]),
        [I(0)]
    );
    assert_eq!(
        call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(chest), s("blade")]),
        [I(1)]
    );
}

/// `ItemPossessor::CountItemsByTag` 0x007630D0 on the party: its location is its Inventory, walked by
/// `Inventory::CreateIterator` (0x00740530): the Backpack and the PlotItems, never the Money. A plot item with the tag
/// counts; a copper one does not.
#[test]
fn count_items_by_tag_0x007630d0_leaves_out_the_partys_copper_and_counts_its_plot_items() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let party = w.party();
    let copper = packed_item(&mut w, &data, party, 2, "coin");
    {
        let d = w.get_mut(copper).unwrap().item.as_mut().unwrap();
        d.base_item = crate::game::items::loot::COPPER;
        d.stack = 50;
    }
    let plot = packed_item(&mut w, &data, party, 2, "coin");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    assert!(
        w.get(party).unwrap().inventory.contains(&copper),
        "fixture: the party holds it"
    );
    assert_eq!(
        call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(party), s("coin")]),
        [I(1)]
    );
}

/// `ItemPossessor::CountItemsByTag` 0x007630D0 on a placeable or a store: its one list is counted whole, a copper item
/// with the tag included (only an Inventory's iterator, 0x00740530, leaves the Money out).
#[test]
fn count_items_by_tag_0x007630d0_counts_a_placeables_and_a_stores_copper() {
    let data = Tables::new();
    for kind in [ObjectType::Placeable, ObjectType::Store] {
        let mut w = World::default();
        let c = creature(&mut w);
        let holder = w.add(kind, "h", "h", w.module(), Vec3::ZERO);
        let copper = packed_item(&mut w, &data, holder, 2, "coin");
        w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = crate::game::items::loot::COPPER;
        packed_item(&mut w, &data, holder, 2, "coin");
        assert!(
            w.get(holder).unwrap().inventory.contains(&copper),
            "fixture: the {kind:?} holds it"
        );
        assert_eq!(
            call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(holder), s("coin")]),
            [I(2)],
            "{kind:?}: the copper counts"
        );
    }
}

/// `ItemPossessor::CountItemsByTag` 0x007630D0: a possessor holding nothing with the tag answers 0 (0x007630EF for no
/// location at all), whatever others hold.
#[test]
fn count_items_by_tag_0x007630d0_answers_0_for_a_possessor_holding_none() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let shop = w.add(ObjectType::Store, "shop", "shop", w.module(), Vec3::ZERO);
    packed_item(&mut w, &data, c, 2, "blade");
    for o in [chest, shop, w.party()] {
        assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(o), s("blade")]), [I(0)]);
    }
}

/// A chest in an area, holding `n` arrows made by CreateItemOnObject: the world, the chest, the arrows.
fn chest_of_arrows(data: &Tables, n: i32) -> (World, u32, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let made = call(
        &mut w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("arrows"), O(chest), I(n), s(""), I(0), I(1)],
    );
    let [O(arrows)] = made[..] else { panic!("{made:?}") };
    let _ = crate::test_support::events(&mut w);
    (w, chest, arrows)
}

/// The item is gone: destroyed, or queued to be.
fn gone(w: &World, item: u32) -> bool {
    w.get(item).is_none_or(|o| o.destroy_pending)
}

/// `REMOVEITEMFROMINVENTORY` (0x0066C400): with one argument the count stays -1 (`CMP argc,2 / JL` at 0x0066C45D, 0x0066C455),
/// so the whole item leaves its holder and is destroyed (0x00762100, slot 0x198 at 0x0066C4CC); the same for a count of
/// the whole stack. Nothing is pushed.
#[test]
fn remove_item_from_inventory_0x0066c400_with_no_count_takes_and_destroys_the_whole_item() {
    let data = Tables::new();
    for args in [vec![], vec![I(5)], vec![I(-1)]] {
        let (mut w, chest, arrows) = chest_of_arrows(&data, 5);
        let mut cells = vec![O(arrows)];
        cells.extend(args);
        assert!(call(&mut w, &data, chest, REMOVE_ITEM, &cells).is_empty());
        assert!(!w.get(chest).unwrap().inventory.contains(&arrows));
        assert!(gone(&w, arrows));
    }
}

/// A count above 0 and below the stack takes that many off as a copy, which is destroyed; the item stays with the rest
/// (ForScript_RemoveItem 0x00762100 with the count popped at 0x0066C46A).
#[test]
fn remove_item_from_inventory_0x0066c400_a_count_below_the_stack_takes_that_many() {
    let data = Tables::new();
    let (mut w, chest, arrows) = chest_of_arrows(&data, 10);
    call(&mut w, &data, chest, REMOVE_ITEM, &[O(arrows), I(3)]);
    assert_eq!(w.get(chest).unwrap().inventory, [arrows]);
    assert!(!gone(&w, arrows));
    assert_eq!(call(&mut w, &data, chest, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(7)]);
}

/// Made ammunition (+0x5D0, `JNZ` at 0x0066C496) is neither taken nor destroyed.
#[test]
fn remove_item_from_inventory_0x0066c400_leaves_made_ammunition() {
    let data = Tables::new();
    let (mut w, chest, arrows) = chest_of_arrows(&data, 5);
    w.get_mut(arrows).unwrap().item.as_mut().unwrap().made = true;
    call(&mut w, &data, chest, REMOVE_ITEM, &[O(arrows)]);
    assert_eq!(w.get(chest).unwrap().inventory, [arrows]);
    assert!(!gone(&w, arrows));
}

/// An object that is not an item (`GetItemById` null, `JZ` at 0x0066C487) is left, the count popped all the same
/// (0x0066C46A before the lookup at 0x0066C47E): nothing is left on the stack.
#[test]
fn remove_item_from_inventory_0x0066c400_does_nothing_for_an_object_not_an_item() {
    let data = Tables::new();
    let (mut w, chest, arrows) = chest_of_arrows(&data, 5);
    for target in [chest, OBJECT_INVALID] {
        assert!(call(&mut w, &data, chest, REMOVE_ITEM, &[O(target), I(2)]).is_empty());
    }
    assert!(!gone(&w, chest));
    assert_eq!(w.get(chest).unwrap().inventory, [arrows]);
    assert_eq!(call(&mut w, &data, chest, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(5)]);
}

/// The take tells the holder, INVENTORY_REMOVED with the item (ForScript_RemoveItem at 0x0066C4A3), before the item's
/// destruction is queued (slot 0x198 at 0x0066C4CC).
#[test]
fn remove_item_from_inventory_0x0066c400_tells_the_holder_before_the_destroy() {
    let data = Tables::new();
    let (mut w, chest, arrows) = chest_of_arrows(&data, 5);
    call(&mut w, &data, chest, REMOVE_ITEM, &[O(arrows)]);
    let queued = w.pending_events();
    let told = queued
        .iter()
        .position(|(to, q)| *to == chest && q.event.kind == EVENT_INVENTORY_REMOVED && q.event.objects == [arrows]);
    assert!(told.is_some(), "the holder is told");
    let destroy = queued
        .iter()
        .position(|(to, q)| *to == arrows && q.event.plain == Some(crate::world::destroy::DESTROY_EVENT));
    if let Some(destroy) = destroy {
        assert!(told < Some(destroy));
    }
    assert!(gone(&w, arrows));
}

/// An item no one holds is destroyed all the same: `ForScript_RemoveItem` answers success with the item for a null
/// location (0x007621B6), so the handler's slot 0x198 call runs (0x0066C4CC).
#[test]
fn remove_item_from_inventory_0x0066c400_destroys_an_item_with_no_holder() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let item = made(&mut w, 2);
    assert!(call(&mut w, &data, c, REMOVE_ITEM, &[O(item)]).is_empty());
    assert!(gone(&w, item));
}

/// A creature's template item it cannot use is not worn but carried, a pool member's (the hero's, whose stats are set
/// before its items) as a native's (`LoadEquipItemList` 0x006BCC30: `CanEquipItemInSlot` 0x006AF630 includes
/// `CanUseItem` 0x006AE8B0, a damaged item failing it; a refusal of reason 2 goes to the backpack).
#[test]
fn a_template_item_its_creature_cannot_use_is_not_worn() {
    let mut data = Tables::new();
    let cracked = ItemTemplate {
        damaged: true,
        ..data.items["sword"].clone()
    };
    data.items.insert("cracked".into(), cracked);
    let entry = |resref: &str, slot| TemplateItem {
        resref: resref.into(),
        stack: Some(1),
        slot,
        set: -1,
        droppable: Some(false),
        stealable: Some(false),
        infinite: None,
    };
    data.creatures.insert(
        "brute".into(),
        TemplateItems {
            equipped: vec![entry("cracked", 0), entry("boots", 6)],
            backpack: vec![],
        },
    );
    for pool_member in [false, true] {
        let mut w = World::default();
        let c = if pool_member { w.hero() } else { creature(&mut w) };
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        give_template_items(&mut f, c, "brute.utc");
        let o = w.get(c).unwrap();
        assert_eq!(
            o.equipped.keys().copied().collect::<Vec<_>>(),
            [6],
            "only the boots are worn (pool member: {pool_member})"
        );
        assert!(w.backpack(c).iter().any(|i| w.get(*i).unwrap().resref == "cracked"));
    }
}

/// A pool member's template armour that asks more than its stats give is carried, not worn, unless the item carries the
/// ignore-requirements property, which the template load keeps at power 0 (the origins' armour has it; `CCItem::ReadFields`
/// 0x007572D0 keeps every entry not -1, the use test 0x006AE8B0 skipping the requirements for it, `IgnoresRequirements`).
#[test]
fn a_pool_members_template_armour_asking_too_much_is_worn_only_if_it_ignores_requirements() {
    let mut data = Tables::new();
    // Base item 90: chest armour asking 14 of property 1.
    data.ints.insert((BITM_BASE, "equippableslots".into(), 90), 16);
    data.ints.insert((BITM_BASE, "type".into(), 90), 4);
    data.ints.insert((BITM_BASE, "stacksize".into(), 90), 1);
    data.ints.insert((BITM_BASE, "reqprop1".into(), 90), 1);
    data.floats.insert((BITM_BASE, "reqprop1val".into(), 90), 14.0);
    let plate = ItemTemplate {
        base_item: 90,
        ..data.items["robe"].clone()
    };
    data.items.insert("plate".into(), plate.clone());
    data.items.insert(
        "plate_free".into(),
        ItemTemplate {
            properties: vec![(10_000, 0)],
            ..plate
        },
    );
    let entry = |resref: &str| TemplateItem {
        resref: resref.into(),
        stack: Some(1),
        slot: 4,
        set: -1,
        droppable: Some(false),
        stealable: Some(false),
        infinite: None,
    };
    for (resref, worn) in [("plate", false), ("plate_free", true)] {
        data.creatures.insert(
            "knight".into(),
            TemplateItems {
                equipped: vec![entry(resref)],
                backpack: vec![],
            },
        );
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .properties
            .store(1, crate::world::properties::BASE, 11.0);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        give_template_items(&mut f, hero, "knight.utc");
        assert_eq!(w.get(hero).unwrap().equipped.contains_key(&4), worn, "{resref}");
        assert_eq!(w.backpack(hero).len(), usize::from(!worn), "{resref}");
    }
}

/// A saved game's load puts a member's worn items back as they were, with no use test (the Equipment loader 0x00797F70
/// adds through the location, not `LoadEquipItemList`'s `CanEquipItemInSlot`) and, `CCCreature::Load` 0x006ABE40 having
/// +0xC58 set, none of their stats added again over the totals the save holds (`OnItemEquipped` 0x006C16E0).
#[test]
fn a_saved_games_worn_item_is_restored_unchecked_and_adds_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let before = (0..16)
        .map(|p| crate::game::combat::property(w.get(hero).unwrap(), p, crate::world::properties::TOTAL))
        .collect::<Vec<_>>();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "boots".into(),
        stack: 1,
        damaged: true,
        ..Default::default()
    };
    let id = restore_item(&mut f, hero, &saved, Holding::Slot { slot: 6, set: 0 }).expect("restored");
    assert_eq!(w.get(hero).unwrap().equipped.get(&6), Some(&id), "worn though unusable");
    let after = (0..16)
        .map(|p| crate::game::combat::property(w.get(hero).unwrap(), p, crate::world::properties::TOTAL))
        .collect::<Vec<_>>();
    assert_eq!(before, after);
}

/// A creature made from its template (CreateObject, the remote's spawn) has its appearance, and the
/// same items a placed one is given: equipped in their slots, the backpack's carried, with the
/// entry's stack and flags.
#[test]
fn a_created_creature_has_its_templates_appearance_and_items() {
    let mut data = Tables::new();
    data.creatures.get_mut("mage").unwrap().backpack[0].stack = Some(4);
    data.creatures.get_mut("mage").unwrap().backpack[0].droppable = Some(true);
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(&mut w), hero, false);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let l = crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    let c = f.create_object(32, "mage.utc", l, "", true, NO_PERM_DEATH_CLEAR);
    let o = w.get(c).unwrap();
    assert_eq!(o.appearance, 12);
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert_eq!(w.get(o.equipped[&4]).unwrap().resref, "robe");
    assert_eq!(o.inventory.len(), 1);
    let i = w.get(o.inventory[0]).unwrap().item.as_ref().unwrap();
    assert_eq!((i.stack, i.droppable), (4, true));
}

#[test]
fn a_placeable_takes_its_templates_items() {
    let data = Tables::new();
    let mut w = World::default();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", OBJECT_INVALID, Vec3::ZERO);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    give_placeable_items(&mut f, chest, "chest.utp");
    let o = w.get(chest).unwrap();
    // The entry whose item is not there is skipped; the others are kept in the list's order.
    assert_eq!(o.inventory.len(), 2);
    let first = w.get(o.inventory[0]).unwrap();
    assert_eq!(first.resref, "sword");
    let i = first.item.as_ref().unwrap();
    assert_eq!((i.stack, i.droppable, i.owner), (3, true, chest));
    assert_eq!(w.get(o.inventory[1]).unwrap().resref, "robe");
    // A creature is not given a placeable's items.
    let c = creature(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    give_placeable_items(&mut f, c, "chest");
    assert!(w.get(c).unwrap().inventory.is_empty());
}

#[test]
fn the_weapon_style_and_the_weapons_columns() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World, resref| {
        let made = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    };
    let equip = |w: &mut World, item, slot| call(w, &data, c, EQUIP_ITEM, &[O(c), O(item), I(slot), I(-1)]);
    let style = |w: &mut World| call(w, &data, c, GET_WEAPON_STYLE, &[O(c)]);
    // GetWeaponStyle: none unarmed; a longsword alone or with a shield single; two dual; a
    // greatsword two-handed; a bow none; an off-hand sword alone none.
    assert_eq!(style(&mut w), [I(0)]);
    // The record behind it (`ChooseWeaponSetRecord`), which `WeaponsDrawn` reads: OW 0, WS 1, DW 3, none -1.
    let record = |w: &World| Some(w.get(c).unwrap().creature.combat.weapon_set().id());
    let sword = make(&mut w, "sword");
    equip(&mut w, sword, 0);
    assert_eq!(style(&mut w), [I(1)]);
    assert_eq!(record(&w), Some(0));
    let shield = make(&mut w, "shield");
    equip(&mut w, shield, 1);
    assert_eq!(style(&mut w), [I(1)]);
    assert_eq!(record(&w), Some(1));
    // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: the main hand's
    // CombatRating 2 and BaseDamage 7, no ArmourPenetration; the shield's nothing.
    assert_eq!(
        call(&mut w, &data, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(1)]),
        [F(2.0)]
    );
    assert_eq!(call(&mut w, &data, c, GET_WEAPON_BASE_DAMAGE, &[O(c), I(1)]), [I(7)]);
    assert_eq!(
        call(&mut w, &data, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(c), I(1)]),
        [F(0.0)]
    );
    assert_eq!(call(&mut w, &data, c, GET_WEAPON_BASE_DAMAGE, &[O(c), I(0)]), [I(0)]);
    let second = make(&mut w, "sword");
    equip(&mut w, second, 1);
    assert_eq!(style(&mut w), [I(2)]);
    assert_eq!(record(&w), Some(3));
    // The swing's hand mask follows that live style (`GetSwingResults`): an off-hand-only blow asks for the off hand's rows.
    let live = w.get(c).unwrap().creature.combat.weapon_style();
    assert_eq!(crate::game::performing::swing_hand_mask(live, [false, true]), 2);
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(sword)]);
    assert_eq!(style(&mut w), [I(0)]);
    let great = make(&mut w, "greatsword");
    equip(&mut w, great, 0);
    assert_eq!(style(&mut w), [I(3)]);
    let bow = make(&mut w, "bow");
    equip(&mut w, bow, 0);
    assert_eq!(style(&mut w), [I(0)]);
    // The attack command's test of a ranged attack (sub-action 15's range): a bow in the main hand, its Range;
    // a melee weapon (whatever its Range column says), none.
    let range = |w: &mut World| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        f.ranged_attack_range(c)
    };
    assert_eq!(range(&mut w), Some(45.0));
    // Its projectile's prj_base row: the bow's arrows', none for a melee weapon.
    let projectile = |w: &mut World| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        f.weapon_projectile(c)
    };
    assert_eq!(projectile(&mut w), Some(1));
    equip(&mut w, great, 0);
    assert_eq!(projectile(&mut w), None);
    assert_eq!(range(&mut w), None);
    equip(&mut w, bow, 0);
    // Not a combat_humanoid (a dragon's tree): the recompute's gate fails and the style stays what it was.
    equip(&mut w, great, 0);
    assert_eq!(style(&mut w), [I(3)]);
    w.get_mut(c).unwrap().appearance = 4;
    equip(&mut w, sword, 0);
    assert_eq!(style(&mut w), [I(3)]);
    // A creature never given a style by the gate has 0 (construction).
    let dragon = creature(&mut w);
    w.get_mut(dragon).unwrap().appearance = 4;
    assert_eq!(call(&mut w, &data, dragon, GET_WEAPON_STYLE, &[O(dragon)]), [I(0)]);
}

#[test]
fn the_ammunition_slot_is_the_engines_and_gives_the_projectile() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World, base: i32| {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let t = ItemTemplate {
            base_item: base,
            stack: 1,
            ..ItemTemplate::default()
        };
        w.get_mut(id).unwrap().item = Some(ItemData::of(&t));
        id
    };
    let projectile = |w: &mut World| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        f.weapon_projectile(c)
    };
    let equip = |w: &mut World, item, slot| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        f.equip(c, item, slot, -1)
    };
    let ammo_base = |w: &World| {
        w.get(c)
            .unwrap()
            .equipped
            .get(&SLOT_RANGEDAMMO)
            .map(|i| w.get(*i).unwrap().item.as_ref().unwrap().base_item)
    };
    // No ammunition and no weapon: no projectile.
    assert_eq!(projectile(&mut w), None);
    // A bow equipped fills slot 2 with its Ammo's base item, and its row is that item's, not the bow's own 9.
    let bow = make(&mut w, 19);
    assert!(equip(&mut w, bow, SLOT_MAIN));
    assert_eq!(ammo_base(&w), Some(27));
    assert_eq!(projectile(&mut w), Some(1));
    // The override wins, and only the main hand's.
    w.get_mut(bow)
        .unwrap()
        .locals
        .ints
        .insert("PROJECTILE_OVERRIDE".into(), 3);
    assert_eq!(projectile(&mut w), Some(3));
    w.get_mut(bow)
        .unwrap()
        .locals
        .ints
        .insert("PROJECTILE_OVERRIDE".into(), 0);
    assert_eq!(projectile(&mut w), Some(1));
    // The ammunition's ITEM_CRUST.
    let ammo = w.get(c).unwrap().equipped[&SLOT_RANGEDAMMO];
    w.get_mut(ammo).unwrap().locals.ints.insert("ITEM_CRUST".into(), 12);
    let crust = |w: &mut World| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        f.weapon_projectile_crust(c)
    };
    assert_eq!(crust(&mut w), 12);
    // No ammunition item, no projectile, whatever the override says.
    w.get_mut(bow)
        .unwrap()
        .locals
        .ints
        .insert("PROJECTILE_OVERRIDE".into(), 3);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.unequip(c, ammo);
    }
    assert_eq!(projectile(&mut w), None);
    w.get_mut(bow)
        .unwrap()
        .locals
        .ints
        .insert("PROJECTILE_OVERRIDE".into(), 0);
    // A crossbow takes the same path; the bow's arrows do not stay.
    let crossbow = make(&mut w, 20);
    assert!(equip(&mut w, crossbow, SLOT_MAIN));
    assert_eq!(ammo_base(&w), Some(28));
    assert_eq!(projectile(&mut w), Some(2));
    // A staff's ammunition is its own, and a melee weapon clears it (the made item is destroyed).
    let staff = make(&mut w, 21);
    assert!(equip(&mut w, staff, SLOT_MAIN));
    assert_eq!(ammo_base(&w), Some(101));
    assert_eq!(projectile(&mut w), Some(6));
    let sword = make(&mut w, 2);
    assert!(equip(&mut w, sword, SLOT_MAIN));
    assert_eq!(ammo_base(&w), None);
    assert_eq!(projectile(&mut w), None);
    // A bow equipped into the other set made its ammunition there, and the switch keeps it.
    let bow2 = make(&mut w, 19);
    assert!(equip_in_set(&mut w, &data, c, bow2, 1));
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.switch_weapon_set(c, 1);
    }
    assert_eq!(ammo_base(&w), Some(27));
    assert_eq!(projectile(&mut w), Some(1));
    // An ability with Flags bit 0 flies the weapon's projectile, another its own.
    let row = |flags, projectile| crate::game::combat::ability::AbilityRow {
        id: 1,
        ability_type: 1,
        cost: 0.0,
        target_type: 0,
        range: 1,
        speed: 0,
        conjure_anim: 0,
        cast_anim: 0,
        projectile,
        conjure_vfx: 0,
        crust: 0,
        flags,
        conjure_unread: false,
        approach_sight: projectile != 0,
    };
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.ability_projectile(c, &row(1, 5)), 1);
    assert_eq!(f.ability_projectile(c, &row(0, 5)), 5);
}

#[test]
fn made_ammunition_is_made_on_adds_spent_by_real_arrows_and_never_kept() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World, base: i32, stack: i32| {
        let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let t = ItemTemplate {
            base_item: base,
            stack,
            ..ItemTemplate::default()
        };
        w.get_mut(id).unwrap().item = Some(ItemData::of(&t));
        id
    };
    let run = |w: &mut World, op: &mut dyn FnMut(&mut Functions<'_>)| {
        let mut f = Functions::new(w);
        f.data = Some(&data);
        op(&mut f);
    };
    let ammo = |w: &World, set: i32| in_slot(w, c, SLOT_RANGEDAMMO, set);
    let bow = make(&mut w, 19, 1);
    run(&mut w, &mut |f| assert!(f.equip(c, bow, SLOT_MAIN, -1)));
    // An add of a launcher makes the ammunition, marked made.
    let made = ammo(&w, 0).unwrap();
    assert!(w.get(made).unwrap().item.as_ref().unwrap().made);
    // Not droppable (0x006A0750): a creature with a launcher it cannot drop has no loot for its body bag (#320).
    assert!(!w.get(made).unwrap().item.as_ref().unwrap().droppable);
    w.get_mut(bow).unwrap().item.as_mut().unwrap().droppable = false;
    assert!(!crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()));
    // Made ammunition raises no inventory event and is not used up by a shot.
    let queued = w.queue_len();
    run(&mut w, &mut |f| f.tell_owner_removed(c, made));
    assert_eq!(w.queue_len(), queued);
    run(&mut w, &mut |f| f.shot_fired(c));
    assert_eq!(ammo(&w, 0), Some(made));
    // Real arrows over it: the made ones are destroyed, not packed; each shot spends one.
    let arrows = make(&mut w, 27, 2);
    run(&mut w, &mut |f| assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, -1)));
    assert_eq!(ammo(&w, 0), Some(arrows));
    assert!(w.get(made).is_none());
    run(&mut w, &mut |f| f.shot_fired(c));
    assert_eq!(w.get(arrows).unwrap().item.as_ref().unwrap().stack, 1);
    assert_eq!(ammo(&w, 0), Some(arrows));
    // The last one deletes the stack and ammunition is made in its place.
    run(&mut w, &mut |f| f.shot_fired(c));
    assert!(w.get(arrows).is_none());
    let again = ammo(&w, 0).unwrap();
    assert!(w.get(again).unwrap().item.as_ref().unwrap().made);
    // Real arrows taken off go to the pack, and ammunition is made in their place.
    let more = make(&mut w, 27, 5);
    run(&mut w, &mut |f| assert!(f.equip(c, more, SLOT_RANGEDAMMO, -1)));
    run(&mut w, &mut |f| assert!(f.unequip(c, more)));
    assert!(w.get(c).unwrap().inventory.contains(&more));
    let third = ammo(&w, 0).unwrap();
    assert!(w.get(third).unwrap().item.as_ref().unwrap().made);
    // Made ammunition taken off directly is destroyed, never packed; a load makes it again.
    run(&mut w, &mut |f| assert!(f.unequip(c, third)));
    assert!(w.get(third).is_none());
    assert_eq!(ammo(&w, 0), None);
    assert!(!w.get(c).unwrap().inventory.contains(&third));
    run(&mut w, &mut |f| make_ammo(f, c));
    assert!(ammo(&w, 0).is_some_and(|a| w.get(a).unwrap().item.as_ref().unwrap().made));
    // A weapon set's switch adds and removes nothing: each set keeps its own made ammunition.
    let bow2 = make(&mut w, 20, 1);
    run(&mut w, &mut |f| assert!(f.equip(c, bow2, SLOT_MAIN, 1)));
    let (first, second) = (ammo(&w, 0).unwrap(), ammo(&w, 1).unwrap());
    assert_ne!(first, second);
    run(&mut w, &mut |f| f.switch_weapon_set(c, 1));
    assert_eq!(ammo(&w, 1), Some(second));
    run(&mut w, &mut |f| f.switch_weapon_set(c, 0));
    assert_eq!(ammo(&w, 0), Some(first));
    // The launcher taken off destroys its set's made ammunition.
    run(&mut w, &mut |f| assert!(f.unequip(c, bow)));
    assert!(w.get(first).is_none());
    assert_eq!(ammo(&w, 0), None);
    assert_eq!(ammo(&w, 1), Some(second));
}

/// MakeAmmunition (0x006A0750): the made item's variation is the launcher's row's DefaultAmmoVariation, 1 where the
/// worksheet has no cell for the row (the table found, 0x006A088D).
#[test]
fn made_ammunition_takes_its_variation_from_the_launchers_row() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "variation_worksheet".to_owned(), 19), 42);
    data.ints.insert((42, "defaultammovariation".to_owned(), 7), 2);
    for (row, want) in [(7, 2), (3, 1)] {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: 19,
            variation: row,
            stack: 1,
            ..ItemTemplate::default()
        }));
        assert!(equip_in_set(&mut w, &data, c, bow, 0));
        let ammo = *w.get(c).unwrap().equipped.get(&SLOT_RANGEDAMMO).unwrap();
        assert_eq!(w.get(ammo).unwrap().item.as_ref().unwrap().variation, want);
    }
}

/// MakeAmmunition (0x006A0750): a worksheet that names no table leaves the made item's variation as it was made (the jump at
/// 0x006A088D), not 1.
#[test]
fn made_ammunition_keeps_its_variation_where_the_worksheet_names_no_table() {
    let mut data = Tables::new();
    /// Fixture: a worksheet id no table has.
    const MISSING_TABLE: i32 = 4242;
    /// Fixture: the shortbow's base item row.
    const SHORTBOW: i32 = 19;
    /// Fixture: the arrows' base item row, the shortbow's `Ammo`.
    const ARROWS: i32 = 27;
    data.ints
        .insert((BITM_BASE, "variation_worksheet".to_owned(), SHORTBOW), MISSING_TABLE);
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: SHORTBOW,
        stack: 1,
        ..ItemTemplate::default()
    }));
    assert!(equip_in_set(&mut w, &data, c, bow, 0));
    let ammo = *w.get(c).unwrap().equipped.get(&SLOT_RANGEDAMMO).unwrap();
    let made = w.get(ammo).unwrap().item.as_ref().unwrap().variation;
    let fresh = ItemData::of(&ItemTemplate {
        base_item: ARROWS,
        stack: 1,
        ..ItemTemplate::default()
    });
    assert_eq!(made, fresh.variation);
}

/// `MoveItemTo` (0x00762990): a destination that is no object refuses the move before the flags' bypass of `CanAdd` (the jump
/// at 0x00762A20): the item stays where it is.
#[test]
fn move_item_to_0x00762990_refuses_a_missing_destination_under_the_no_limit_flags() {
    /// Fixture: the longsword's base item row.
    const LONGSWORD: i32 = 2;
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(sword).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: LONGSWORD,
        stack: 1,
        ..ItemTemplate::default()
    }));
    assert!(equip_in_set(&mut w, &data, c, sword, 0));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!f.with_flags(NO_CAN_ADD, |f| f.move_into(sword, OBJECT_INVALID)));
    assert!(!f.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(sword, OBJECT_INVALID)));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
}

/// Two chests (placeables: a plain repository, nothing exempt from the limit), the first holding one sword, the second
/// with room for `room` entries.
fn two_chests(w: &mut World, room: i32) -> (u32, u32, u32) {
    let from = w.add(ObjectType::Placeable, "from", "", w.module(), Vec3::ZERO);
    let to = w.add(ObjectType::Placeable, "to", "", w.module(), Vec3::ZERO);
    let sword = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(sword).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 2,
        stack: 1,
        ..ItemTemplate::default()
    }));
    {
        let mut f = Functions::new(w);
        assert!(f.move_into(sword, from));
    }
    w.get_mut(to)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, room);
    (from, to, sword)
}

/// MoveItem (0x00665EF0) pops the source, the target, then the item (0x00665F2A, 0x00665F5F, 0x00665F77), and the move is
/// into the second (ForScript_MoveItem 0x007633F0 called on EDI at 0x00665FDB).
#[test]
fn script_command_moveitem_0x00665ef0_moves_the_third_into_the_second() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(to), O(sword)]);
    assert_eq!(w.get(to).unwrap().inventory, [sword]);
    assert!(!w.get(from).unwrap().inventory.contains(&sword));
}

/// A source that holds no items (GetItemPossessorById 0x005D5C20 null, JZ at 0x00665FBA): nothing moves.
#[test]
fn script_command_moveitem_0x00665ef0_moves_nothing_from_a_source_not_a_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    for source in [area, sword, OBJECT_INVALID] {
        call(&mut w, &data, from, MOVE_ITEM, &[O(source), O(to), O(sword)]);
        assert!(w.get(to).unwrap().inventory.is_empty());
        assert!(w.get(from).unwrap().inventory.contains(&sword));
    }
}

/// A target that holds no items (JZ at 0x00665FBE), an area or an item: nothing moves.
#[test]
fn script_command_moveitem_0x00665ef0_moves_nothing_into_a_target_not_a_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, _, sword) = two_chests(&mut w, 5);
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    for target in [area, sword, OBJECT_INVALID] {
        call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(target), O(sword)]);
        assert!(w.get(from).unwrap().inventory.contains(&sword));
        assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, from);
    }
}

/// A third object that is no item (GetItemById 0x005D5870 null, JZ at 0x00665FB6): nothing moves.
#[test]
fn script_command_moveitem_0x00665ef0_moves_nothing_that_is_not_an_item() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    let other = w.add(ObjectType::Placeable, "o", "", w.module(), Vec3::ZERO);
    for thing in [other, OBJECT_INVALID] {
        call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(to), O(thing)]);
        assert!(w.get(to).unwrap().inventory.is_empty());
    }
    assert!(w.get(from).unwrap().inventory.contains(&sword));
}

/// ForScript_MoveItem (0x007633F0) is given the item and the target alone (0x00763417, 0x0076341E, 0x00763427): the item
/// leaves whoever holds it, the source given being any possessor, one not holding it too.
#[test]
fn script_command_moveitem_0x00665ef0_takes_the_item_from_whoever_holds_it() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    let bystander = w.add(ObjectType::Placeable, "b", "", w.module(), Vec3::ZERO);
    call(&mut w, &data, from, MOVE_ITEM, &[O(bystander), O(to), O(sword)]);
    assert_eq!(w.get(to).unwrap().inventory, [sword]);
    assert!(!w.get(from).unwrap().inventory.contains(&sword));
    assert!(w.get(bystander).unwrap().inventory.is_empty());
}

/// g_inventoryFlags |= 0x10 ([`NO_CAN_ADD`], 0x00665FCF) around the move: a chest with no room takes the item.
#[test]
fn script_command_moveitem_0x00665ef0_puts_the_item_in_a_target_with_no_room() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(to), O(sword)]);
    assert_eq!(w.get(to).unwrap().inventory, [sword]);
}

/// g_inventoryFlags is put back as it was (0x00665FF2): a bit set before stays, 0x10 is not left set.
#[test]
fn script_command_moveitem_0x00665ef0_restores_the_inventory_flags() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(to), O(sword)]);
    assert_eq!(w.inventory_flags, NO_ALERT);
}

/// The handler returns 0 with nothing pushed (XOR EAX,EAX at 0x00665FF8), whether it moved or not.
#[test]
fn script_command_moveitem_0x00665ef0_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    assert!(call(&mut w, &data, from, MOVE_ITEM, &[O(sword), O(to), O(sword)]).is_empty());
    assert!(call(&mut w, &data, from, MOVE_ITEM, &[O(from), O(to), O(sword)]).is_empty());
}

/// MoveAllItems (0x00666020) pops the source, then the target (0x00666035, 0x0066605C); ForScript_MoveAllItems is called
/// on the target's possessor (0x00666099) with the source's id: the first's items go into the second.
#[test]
fn script_command_moveallitems_0x00666020_moves_the_firsts_items_into_the_second() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(to)]);
    assert_eq!(w.get(to).unwrap().inventory, [sword]);
    assert!(w.get(from).unwrap().inventory.is_empty());
}

/// A source that holds no items (GetItemPossessorById 0x005D5C20 null, JZ at 0x0066608A): nothing moves.
#[test]
fn script_command_moveallitems_0x00666020_moves_nothing_from_a_source_not_a_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    for source in [area, sword, OBJECT_INVALID] {
        call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(source), O(to)]);
        assert!(w.get(to).unwrap().inventory.is_empty());
    }
    assert_eq!(w.get(from).unwrap().inventory, [sword]);
}

/// A target that holds no items (JZ at 0x0066608E), an area or an item: nothing moves, the source keeps its items.
#[test]
fn script_command_moveallitems_0x00666020_moves_nothing_into_a_target_not_a_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, _, sword) = two_chests(&mut w, 5);
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(other).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 2,
        stack: 1,
        ..ItemTemplate::default()
    }));
    for target in [area, other, OBJECT_INVALID] {
        call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(target)]);
        assert_eq!(w.get(from).unwrap().inventory, [sword]);
        assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, from);
    }
    assert!(w.get(area).unwrap().inventory.is_empty());
}

/// The source's own item location (vtable +0x18, 0x007635CC) alone moves: a creature's backpack goes, what it wears stays.
#[test]
fn script_command_moveallitems_0x00666020_leaves_the_sources_equipment() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let worn = made(&mut w, 2);
    let carried = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, worn, SLOT_MAIN, -1));
        f.put_in(c, carried);
    }
    call(&mut w, &data, c, MOVE_ALL_ITEMS, &[O(c), O(chest)]);
    assert_eq!(w.backpack(chest).to_vec(), [carried]);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&worn));
}

/// No inventory flag is set around the move (no write of g_inventoryFlags in 0x00666020 or 0x00763570): a target with no
/// room refuses the item, which stays in the source, and the flags are as they were.
#[test]
fn script_command_moveallitems_0x00666020_keeps_the_targets_room_test() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    w.inventory_flags = NO_ALERT;
    call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(to)]);
    assert!(w.get(to).unwrap().inventory.is_empty());
    assert_eq!(w.get(from).unwrap().inventory, [sword]);
    assert_eq!(w.inventory_flags, NO_ALERT);
}

/// The handler returns 0 with nothing pushed (XOR EAX,EAX at 0x006660A9), whether it moved or not.
#[test]
fn script_command_moveallitems_0x00666020_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, _) = two_chests(&mut w, 5);
    assert!(call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(OBJECT_INVALID), O(to)]).is_empty());
    assert!(call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(to)]).is_empty());
}

/// `ScriptBackend::ForScript_MoveAllItems` 0x00763570: a creature's and the party's item location is the Inventory
/// (`CCCreature::GetItemLocation` 0x006BA800, `CCParty::GetItemLocation` 0x0062EC90), walked by
/// `Inventory::CreateIterator` (0x00740530): the Backpack's items and the PlotItems' move, the Money's copper stays.
#[test]
fn for_script_move_all_items_0x00763570_moves_an_inventorys_plot_items_but_not_its_copper() {
    let data = Tables::new();
    for party_source in [false, true] {
        let mut w = World::default();
        let c = creature(&mut w);
        let source = if party_source { w.party() } else { c };
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
        let plain = packed_item(&mut w, &data, source, 2, "a");
        let plot = packed_item(&mut w, &data, source, 2, "b");
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        let copper = packed_item(&mut w, &data, source, 2, "c");
        w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = crate::game::items::loot::COPPER;
        assert!(
            w.backpack(source).contains(&copper),
            "fixture: the source holds the copper"
        );
        call(&mut w, &data, c, MOVE_ALL_ITEMS, &[O(source), O(chest)]);
        let moved = w.backpack(chest).to_vec();
        assert!(
            moved.contains(&plain) && moved.contains(&plot),
            "party {party_source}: the Backpack's and the PlotItems' items move: {moved:?}"
        );
        assert!(!moved.contains(&copper), "party {party_source}: the copper does not");
        assert_eq!(
            w.backpack(source).to_vec(),
            [copper],
            "party {party_source}: only the copper stays"
        );
    }
}

/// `ScriptBackend::ForScript_MoveAllItems` 0x00763570: a placeable's item location is its one list, moved whole: a
/// copper item it holds goes with the rest (only an Inventory's iterator, 0x00740530, leaves the Money out).
#[test]
fn for_script_move_all_items_0x00763570_moves_a_placeables_copper() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    let copper = packed_item(&mut w, &data, from, 2, "c");
    w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = crate::game::items::loot::COPPER;
    call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(to)]);
    let moved = w.backpack(to).to_vec();
    assert!(moved.contains(&sword) && moved.contains(&copper), "{moved:?}");
    assert!(w.backpack(from).is_empty());
}

/// `ItemLocation::MoveAllItems` 0x00762E90 under `ForScript_MoveAllItems` 0x00763570: the list is gathered first, then each
/// item moved by itself (`MoveItemList` 0x00762D60): with room for one, the first goes and the second, refused, stays in
/// the source; the first's move is not undone.
#[test]
fn for_script_move_all_items_0x00763570_moves_what_fits_and_leaves_the_rest() {
    let data = Tables::new();
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 1);
    let second = packed_item(&mut w, &data, from, 2, "b");
    assert_eq!(
        w.backpack(from).to_vec(),
        [sword, second],
        "fixture: the source's order"
    );
    call(&mut w, &data, from, MOVE_ALL_ITEMS, &[O(from), O(to)]);
    assert_eq!(w.backpack(to).to_vec(), [sword]);
    assert_eq!(w.backpack(from).to_vec(), [second]);
}

/// `ScriptBackend::ForScript_MoveAllItems` 0x00763570: an Inventory's iterator (`Inventory::CreateIterator` 0x00740530)
/// lists the Backpack's items (+0x8, 0x00740566) before the PlotItems' (+0x18, 0x00740582), and the moves are made in that
/// order (`MoveItemList` 0x00762D60): into a chest with room for one, the plain item goes though the plot item was put in
/// the pack first, and the plot item, refused, stays.
#[test]
fn for_script_move_all_items_0x00763570_moves_the_backpacks_items_before_the_plot_items() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    w.get_mut(chest)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, 1);
    let plot = packed_item(&mut w, &data, c, 2, "b");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    let plain = packed_item(&mut w, &data, c, 2, "a");
    // The one list Paragon keeps for the pack, set with the plot item ahead of the plain one.
    let pack = w.pack_of(c);
    w.get_mut(pack).unwrap().inventory = vec![plot, plain];
    call(&mut w, &data, c, MOVE_ALL_ITEMS, &[O(c), O(chest)]);
    assert_eq!(w.backpack(chest).to_vec(), [plain]);
    assert_eq!(w.backpack(c).to_vec(), [plot]);
}

/// `CanAddChecked` (0x007611A0) answers true while the global inventory flags hold 0x100 (0x007611A0..0x007611AE), before
/// the destination's own `CanAdd` is asked: a sword goes into a chest with no room under that flag alone.
#[test]
fn can_add_checked_0x007611a0_lets_any_add_through_under_the_flag_0x100() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.world.inventory_flags & NO_CAN_ADD, 0);
    assert!(f.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(sword, to)));
    assert_eq!(f.world.get(to).unwrap().inventory, [sword]);
    assert!(!f.world.get(from).unwrap().inventory.contains(&sword));
}

/// With 0x100 clear, no item is refused (`TEST EAX,EAX / JZ` at 0x007611B5 to `XOR EAX,EAX`): nothing goes in, even into a
/// chest with room.
#[test]
fn can_add_checked_0x007611a0_refuses_no_item() {
    let mut w = World::default();
    let (_, to, _) = two_chests(&mut w, 5);
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(OBJECT_INVALID, to));
    assert!(f.world.get(to).unwrap().inventory.is_empty());
}

/// With 0x100 clear and an item, the answer is the destination's own `CanAdd` (the slot +0x30 call at 0x007611C5): a
/// chest with no room refuses the sword, which stays in the chest it was in; one with room takes it.
#[test]
fn can_add_checked_0x007611a0_answers_the_destinations_own_can_add() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(sword, to));
    assert!(f.world.get(to).unwrap().inventory.is_empty());
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, from);
    f.world
        .get_mut(to)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, 1);
    assert!(f.move_into(sword, to));
    assert_eq!(f.world.get(to).unwrap().inventory, [sword]);
    assert!(f.world.get(from).unwrap().inventory.is_empty());
}

/// The INVENTORY_ADDED and INVENTORY_REMOVED events queued for `item`, by kind, with whom each goes to.
fn moved_events_of(w: &mut World, item: u32) -> (Vec<u32>, Vec<u32>) {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for (to, e) in w.take_due_for_test() {
        if e.objects.first() != Some(&item) {
            continue;
        }
        if e.kind == EVENT_INVENTORY_ADDED {
            added.push(to);
        } else if e.kind == EVENT_INVENTORY_REMOVED {
            removed.push(to);
        }
    }
    (added, removed)
}

/// `MoveItemTo` (0x00762990): no item (the JZ at 0x00762A18) or no destination (the JZ at 0x00762A20) ends the move at
/// the default ItemMove: refused, nothing taken out of the chest and no event.
#[test]
fn move_item_to_0x00762990_refuses_a_missing_item_or_destination() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    w.take_due_for_test();
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(OBJECT_INVALID, to));
    assert!(!f.move_into(sword, OBJECT_INVALID));
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, from);
    assert!(f.world.get(to).unwrap().inventory.is_empty());
    assert_eq!(moved_events_of(&mut w, sword), (vec![], vec![]));
}

/// `MoveItemTo` (0x00762990): an item already in the location it is moved to (+0x4E8 the destination at 0x00762A26, the
/// location's slot +0x20 true) is a move done (the result byte set to 1 at 0x00762A79) with nothing moved: still there,
/// no event, even into a chest with no room (CanAddChecked is never asked on that path).
#[test]
fn move_item_to_0x00762990_an_item_already_there_is_a_move_done_with_nothing_moved() {
    let mut w = World::default();
    let (from, _, sword) = two_chests(&mut w, 5);
    w.get_mut(from)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, 1);
    w.take_due_for_test();
    let mut f = Functions::new(&mut w);
    assert!(f.move_into(sword, from));
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, from);
    assert_eq!(moved_events_of(&mut w, sword), (vec![], vec![]));
}

/// `MoveItemTo` (0x00762990): the "already there" test is the item's location (+0x4E8 at 0x00762A26), not its holder: a
/// sword the creature wears is in its equipment, so a move into the creature's backpack moves it out of the slot.
#[test]
fn move_item_to_0x00762990_moves_a_worn_item_into_the_same_creatures_backpack() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    assert!(equip_in_set(&mut w, &data, c, sword, 0));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.move_into(sword, c));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), None);
    let pack = f.world.pack_of(c);
    assert!(f.world.get(pack).unwrap().inventory.contains(&sword));
    assert_eq!(f.item(sword).unwrap().owner, pack);
}

/// `MoveItemTo` (0x00762990): a destination whose `CanAddChecked` (0x007611A0, at 0x00762AAD) refuses ends the move
/// before the remove (the JZ at 0x00762AB8): the sword stays in its chest, its holder unchanged, and no event is raised.
#[test]
fn move_item_to_0x00762990_a_refused_add_leaves_the_item_where_it_was_and_raises_nothing() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    w.take_due_for_test();
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(sword, to));
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, from);
    assert!(f.world.get(to).unwrap().inventory.is_empty());
    assert_eq!(moved_events_of(&mut w, sword), (vec![], vec![]));
}

/// `MoveItemTo` (0x00762990): an item with no location needs no `CanRemoveChecked` (+0x4E8 null, the JZ at 0x00762A93
/// to `MOV BL,1`): it goes into a chest with room, and the chest is told.
#[test]
fn move_item_to_0x00762990_moves_an_item_held_by_no_one() {
    let mut w = World::default();
    let (_, to, _) = two_chests(&mut w, 5);
    let loose = made(&mut w, 2);
    w.take_due_for_test();
    let mut f = Functions::new(&mut w);
    assert!(f.move_into(loose, to));
    assert_eq!(f.world.get(to).unwrap().inventory, [loose]);
    assert_eq!(f.item(loose).unwrap().owner, to);
    let (added, removed) = moved_events_of(&mut w, loose);
    assert_eq!(added, [to]);
    assert!(removed.is_empty());
}

/// `MoveItemTo` (0x00762990): otherwise the item is taken out of its holder (`ForScript_RemoveItem` with -1, the whole
/// stack, 0x00762ABA..0x00762AC5), INVENTORY_REMOVED to the chest it left, then added to the destination (`TryAddItem`
/// 0x00762AEE), INVENTORY_ADDED to the chest it went to; the move answers the add's result (done).
#[test]
fn move_item_to_0x00762990_removes_the_whole_stack_then_adds_it_and_tells_both_holders() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().stack = 5;
    w.take_due_for_test();
    let mut f = Functions::new(&mut w);
    assert!(f.move_into(sword, to));
    assert!(f.world.get(from).unwrap().inventory.is_empty());
    assert_eq!(f.world.get(to).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, to);
    assert_eq!(f.item(sword).unwrap().stack, 5);
    let (added, removed) = moved_events_of(&mut w, sword);
    assert_eq!(removed, [from]);
    assert_eq!(added, [to]);
}

/// `MoveItemToSlot` (0x00762C40): no item (the JZ at 0x00762C95) answers the default ItemMove, a move not done, before the
/// global item flags are read or written (0x00762C9B is past the jump): nothing goes into the chest and the caller's flags
/// are as they were.
#[test]
fn move_item_to_slot_0x00762c40_no_item_is_a_move_not_done_with_the_flags_untouched() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    w.take_due_for_test();
    w.inventory_flags = NO_CAN_ADD;
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(OBJECT_INVALID, to));
    assert_eq!(f.world.inventory_flags, NO_CAN_ADD);
    assert!(f.world.get(to).unwrap().inventory.is_empty());
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
}

/// `MoveItemToSlot` (0x00762C40): the item goes to the place the destination finds for it (`FindLocationForOrInvalid`
/// 0x00761340, CALL 0x00762CBD) through `MoveItemTo` (CALL 0x00762CCA): out of the chest it was in and into a chest that
/// already holds an item, beside it, the move answered done.
#[test]
fn move_item_to_slot_0x00762c40_moves_the_item_into_the_destinations_inventory() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 5);
    // Another base item than the sword's: the two cannot stack.
    let other = made(&mut w, 3);
    let mut f = Functions::new(&mut w);
    assert!(f.move_into(other, to));
    assert!(f.move_into(sword, to));
    assert!(f.world.get(from).unwrap().inventory.is_empty());
    let held = &f.world.get(to).unwrap().inventory;
    assert_eq!(held.len(), 2);
    assert!(held.contains(&sword) && held.contains(&other));
    assert_eq!(f.item(sword).unwrap().owner, to);
}

/// `MoveItemToSlot` (0x00762C40) answers `MoveItemTo`'s own result (the copy at 0x00762D06 of the record 0x00762990
/// filled): not done for a destination that is no object or one that refuses the item, the item left where it was; done
/// for an item already in the destination, nothing moved.
#[test]
fn move_item_to_slot_0x00762c40_answers_the_result_of_move_item_to() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    let mut f = Functions::new(&mut w);
    assert!(!f.move_into(sword, OBJECT_INVALID));
    assert!(!f.move_into(sword, to));
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert_eq!(f.item(sword).unwrap().owner, from);
    assert!(f.move_into(sword, from));
    assert_eq!(f.world.get(from).unwrap().inventory, [sword]);
    assert!(f.world.get(to).unwrap().inventory.is_empty());
}

/// `MoveItemToSlot` (0x00762C40): the global item flags are saved (0x00762CA0), or'd with 8 for the move (0x00762CA2) and
/// put back (0x00762D1C). The caller's bits hold during the move (0x10 lets the sword into a chest with no room) and are
/// exactly the caller's after, bit 3 not left set, whether the move was done or refused.
#[test]
fn move_item_to_slot_0x00762c40_puts_the_callers_flags_back_after_the_move() {
    let mut w = World::default();
    let (from, to, sword) = two_chests(&mut w, 0);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.world.inventory_flags, 0);
    assert!(!f.move_into(sword, to));
    assert_eq!(f.world.inventory_flags, 0);
    f.world.inventory_flags = NO_CAN_ADD;
    assert!(f.move_into(sword, to));
    assert_eq!(f.world.inventory_flags, NO_CAN_ADD);
    assert_eq!(f.world.inventory_flags & ADD_ITEM_TO, 0);
    assert_eq!(f.world.get(to).unwrap().inventory, [sword]);
    assert!(f.world.get(from).unwrap().inventory.is_empty());
}

/// MakeAmmunition (0x006A0750) makes nothing under the global flag 0x200 (0x006A0795), the flag a weapon-set switch holds:
/// the launcher's slot 2 stays empty.
#[test]
fn make_ammunition_makes_nothing_under_the_switchs_flag() {
    let data = Tables::new();
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 19,
        stack: 1,
        ..ItemTemplate::default()
    }));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.with_flags(NO_AMMO, |f| f.equip(c, bow, SLOT_MAIN, -1)));
    assert!(!w.get(c).unwrap().equipped.contains_key(&SLOT_RANGEDAMMO));
}

/// Fixture: the shortbow's base item row, whose `Ammo` is the arrows'.
const DESTROY_BOW: i32 = 19;
/// Fixture: the arrows' base item row.
const DESTROY_ARROWS: i32 = 27;

/// A creature (its script set, so its UNEQUIP is logged) with a shortbow in `set`, which made its ammunition there.
fn bow_in_set(w: &mut World, data: &Tables, c: u32, set: i32) -> u32 {
    let bow = made(w, DESTROY_BOW);
    assert!(equip_in_set(w, data, c, bow, set));
    let ammo = in_slot(w, c, SLOT_RANGEDAMMO, set).unwrap();
    assert!(w.get(ammo).unwrap().item.as_ref().unwrap().made);
    ammo
}

/// `DestroyMadeAmmo` (0x006A5CD0) does nothing under the global flag 0x200 (0x006A5D0E): the made ammunition stays in its
/// slot.
#[test]
fn destroy_made_ammo_0x006a5cd0_does_nothing_under_the_flag_0x200() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.with_flags(NO_AMMO, |f| f.destroy_made_ammo(c, 0));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(ammo));
    assert!(f.world.get(ammo).is_some());
}

/// `DestroyMadeAmmo` (0x006A5CD0): made ammunition in the set's RANGEDAMMO slot is taken out (`ForScript_RemoveItem`
/// 0x006A5D7C) and destroyed (slot 0x198, 0x006A5DA4), never put in the backpack.
#[test]
fn destroy_made_ammo_0x006a5cd0_removes_and_destroys_the_made_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 0));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
    assert!(f.world.get(ammo).is_none());
    assert!(!f.world.get(c).unwrap().inventory.contains(&ammo));
}

/// `DestroyMadeAmmo` (0x006A5CD0): ammunition that is not made (+0x5D0 clear, 0x006A5D72) stays in its slot.
#[test]
fn destroy_made_ammo_0x006a5cd0_leaves_real_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    bow_in_set(&mut w, &data, c, 0);
    let arrows = made(&mut w, DESTROY_ARROWS);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, 0));
    f.log.clear();
    f.world.take_raised_now();
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 0));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(arrows));
    assert!(f.world.get(arrows).is_some());
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
}

/// `DestroyMadeAmmo` (0x006A5CD0): with the set's RANGEDAMMO slot (slot 2, 0x006A5D1B) empty, `GetItemAt` answers 0 and the
/// `JZ` at 0x006A5D63 ends the call: the sword in the main hand stays and no UNEQUIP is raised.
#[test]
fn destroy_made_ammo_0x006a5cd0_does_nothing_for_an_empty_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, 0));
    f.log.clear();
    f.world.take_raised_now();
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 0));
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), Some(sword));
    assert!(f.world.get(sword).is_some());
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
}

/// `DestroyMadeAmmo` (0x006A5CD0) reads the set it is given (0x006A5D14), active or not: the other set's made ammunition
/// stays.
#[test]
fn destroy_made_ammo_0x006a5cd0_acts_on_the_given_set_alone() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let active = bow_in_set(&mut w, &data, c, 0);
    let waiting = bow_in_set(&mut w, &data, c, 1);
    assert_eq!(active_set(&w, c), 0);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 1));
    assert!(f.world.get(waiting).is_none());
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 1), None);
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(active));
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 0));
    assert!(f.world.get(active).is_none());
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
}

/// `DestroyMadeAmmo` (0x006A5CD0): the removal out of a worn slot (`ForScript_RemoveItem` 0x00762100) runs the creature's
/// on-unequip, which raises no UNEQUIP script event for made ammunition (`OnItemUnequipped` 0x006C19F0 tests the item's
/// +0x5D0 and jumps past the event, `JNZ` at 0x006C1AF9); the ammunition is still out of its slot and destroyed.
#[test]
fn destroy_made_ammo_0x006a5cd0_raises_no_unequip_event_for_made_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    f.with_flags(NO_EVENTS | NO_NEW_MARK, |f| f.destroy_made_ammo(c, 0));
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
    assert!(f.world.get(ammo).is_none());
}

fn equip_in_set(w: &mut World, data: &Tables, c: u32, item: u32, set: i32) -> bool {
    let mut f = Functions::new(w);
    f.data = Some(data);
    f.equip(c, item, SLOT_MAIN, set)
}

/// The item a creature's main hand of `set` holds, taken off it by its holder's removal (`take_item`), which runs the
/// equipment's remove callback (`Equipment::OnItemRemoved` 0x00797E20); the log of the removal.
fn removed_from_main(w: &mut World, data: &Tables, c: u32, set: i32, flags: u32) -> Vec<String> {
    let item = in_slot(w, c, SLOT_MAIN, set).unwrap();
    w.take_raised_now();
    let mut f = Functions::new(w);
    f.data = Some(data);
    f.with_flags(flags, |f| f.take_item(item));
    f.log
}

/// `Equipment::OnItemRemoved` (0x00797E20): an item leaving a slot of the active set has the on-unequip run (the set compare
/// at 0x00797E53, CALL 0x006C19F0 at 0x00797E67): UNEQUIP reaches the creature once.
#[test]
fn equipment_on_item_removed_0x00797e20_unequips_an_item_of_the_active_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    assert!(equip_in_set(&mut w, &data, c, sword, 0));
    assert_eq!(active_set(&w, c), 0);
    removed_from_main(&mut w, &data, c, 0, 0);
    assert_eq!(sent(&w, EVENT_UNEQUIP, c), 1);
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), None);
}

/// `Equipment::OnItemRemoved` (0x00797E20): an item leaving a stowed set is no on-unequip (JNZ at 0x00797E55): no UNEQUIP.
#[test]
fn equipment_on_item_removed_0x00797e20_raises_no_unequip_for_a_stowed_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    assert!(equip_in_set(&mut w, &data, c, sword, 1));
    assert_eq!(active_set(&w, c), 0);
    removed_from_main(&mut w, &data, c, 1, 0);
    assert_eq!(sent(&w, EVENT_UNEQUIP, c), 0);
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 1), None);
}

/// `Equipment::OnItemRemoved` (0x00797E20): a launcher (bitm_base `Ammo` not 0, 0x00797E91) leaving the active set has that
/// set's made ammunition destroyed (`DestroyMadeAmmo` at 0x00797EA1).
#[test]
fn equipment_on_item_removed_0x00797e20_a_launcher_destroys_its_sets_made_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    removed_from_main(&mut w, &data, c, 0, 0);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), None);
    assert!(w.get(ammo).is_none());
}

/// A launcher destroyed while worn is taken from its possessor first (`CCItem::EventHandler` 0x00753B10,
/// `ForScript_RemoveItem` 0x00762100), its bitm_base `Ammo` read from the game's tables, so its set's made ammunition is
/// destroyed with it (`Equipment::OnItemRemoved` 0x00797E20, `DestroyMadeAmmo` at 0x00797EA1).
#[test]
fn a_destroyed_worn_launcher_destroys_its_sets_made_ammunition_with_the_games_tables() {
    let data: &'static Tables = Box::leak(Box::new(Tables::new()));
    let (mut w, c) = rigged(data);
    let ammo = bow_in_set(&mut w, data, c, 0);
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    crate::test_support::install_scripts(&mut w, ScriptTable(HashMap::new()), Some(data));
    crate::game::items::remove_before_destroy(&mut w, bow);
    assert!(w.get(ammo).is_none());
}

/// `Equipment::OnItemRemoved` (0x00797E20): the ammunition destroyed is the set the launcher left (EDI pushed at
/// 0x00797EA0), a stowed one too: the active set's made ammunition stays.
#[test]
fn equipment_on_item_removed_0x00797e20_a_stowed_launcher_destroys_its_own_sets_ammunition_alone() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let active = bow_in_set(&mut w, &data, c, 0);
    let waiting = bow_in_set(&mut w, &data, c, 1);
    removed_from_main(&mut w, &data, c, 1, 0);
    assert!(w.get(waiting).is_none());
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 1), None);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), Some(active));
}

/// `Equipment::OnItemRemoved` (0x00797E20): an item whose `Ammo` is 0 (the read's 0 at 0x00797E74, the test at 0x00797E96)
/// destroys nothing: the made ammunition in its set's RANGEDAMMO stays.
#[test]
fn equipment_on_item_removed_0x00797e20_an_item_with_no_ammo_destroys_no_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    // The bow's hand given to a sword as it stands, the made arrows left in RANGEDAMMO.
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    let sword = made(&mut w, LONGSWORD);
    w.get_mut(c).unwrap().equipped.insert(SLOT_MAIN, sword);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().owner = c;
    w.get_mut(bow).unwrap().item.as_mut().unwrap().owner = OBJECT_INVALID;
    removed_from_main(&mut w, &data, c, 0, 0);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), Some(ammo));
    assert!(w.get(ammo).is_some());
}

/// `Equipment::OnItemRemoved` (0x00797E20): real ammunition in RANGEDAMMO stays when the launcher goes (`DestroyMadeAmmo`
/// 0x006A5CD0 takes made ammunition alone).
#[test]
fn equipment_on_item_removed_0x00797e20_a_launcher_leaves_real_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    bow_in_set(&mut w, &data, c, 0);
    let arrows = made(&mut w, DESTROY_ARROWS);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, 0));
    }
    removed_from_main(&mut w, &data, c, 0, 0);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), Some(arrows));
    assert!(w.get(arrows).is_some());
}

/// The creature's script for the order test: prints its event's type, then whether `ammo` is still an object
/// (`IsObjectValid`; `GetItemInEquipSlot` answers none for made ammunition, so the slot cannot be asked).
struct AmmoWatch(Arc<Script>);

impl crate::scripting::events::Scripts for AmmoWatch {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "creature_core").then(|| self.0.clone())
    }
}

fn ammo_watch(ammo: u32) -> AmmoWatch {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_TYPE, INT_TO_STRING, IS_OBJECT_VALID, PRINT_STRING,
    };
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    let ops = vec![
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        int(0),
        Op::Const(Value::Object(ammo)),
        action(IS_OBJECT_VALID, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        Op::Retn,
    ];
    AmmoWatch(Arc::new(Script::assemble("creature_core", ops)))
}

/// `Equipment::OnItemRemoved` (0x00797E20): the on-unequip (0x00797E67) runs before the made ammunition is destroyed
/// (0x00797EA1), so the launcher's UNEQUIP handler still finds the made arrows an object; they are gone after.
#[test]
fn equipment_on_item_removed_0x00797e20_unequips_before_destroying_the_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    let mut scripts = ammo_watch(ammo);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.scripts = Some(&mut scripts);
    f.take_item(bow);
    let log = f.log.clone();
    let at = log
        .iter()
        .position(|l| *l == EVENT_UNEQUIP.to_string())
        .unwrap_or_else(|| panic!("{log:?}"));
    assert_eq!(log[at + 1], "1", "{log:?}");
    assert_eq!(log.iter().filter(|l| **l == EVENT_UNEQUIP.to_string()).count(), 1);
    assert!(f.world.get(ammo).is_none());
}

/// `Equipment::OnItemRemoved` (0x00797E20) under the inventory flag 0x200 (a weapon-set switch's): `DestroyMadeAmmo`
/// (0x006A5D0E) does nothing, so the launcher's made ammunition stays in its slot.
#[test]
fn equipment_on_item_removed_0x00797e20_keeps_the_ammunition_under_the_flag_0x200() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    removed_from_main(&mut w, &data, c, 0, NO_AMMO);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), Some(ammo));
    assert!(w.get(ammo).is_some());
}

/// `Equipment::OnItemRemoved` (0x00797E20): a record's set not below `GetSetCount` (0x00797E3F, the -1 an equip of the
/// active set gives) is the active set: the bow equipped with -1 is unequipped and the active set's made ammunition
/// destroyed.
#[test]
fn equipment_on_item_removed_0x00797e20_takes_a_set_past_the_count_as_the_active_one() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bow = made(&mut w, DESTROY_BOW);
    assert!(equip_in_set(&mut w, &data, c, bow, -1));
    let ammo = in_slot(&w, c, SLOT_RANGEDAMMO, 0).unwrap();
    removed_from_main(&mut w, &data, c, 0, 0);
    assert_eq!(sent(&w, EVENT_UNEQUIP, c), 1);
    assert!(w.get(ammo).is_none());
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), None);
}

/// A sword equipped over the bow (the move's displaced item, 0x006BCA5D) runs the bow's remove callback (0x00797E20): the
/// bow goes to the backpack with its UNEQUIP, and its made ammunition is destroyed.
#[test]
fn equipment_on_item_removed_0x00797e20_runs_for_a_launcher_displaced_by_an_equip() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, sword, SLOT_MAIN, 0));
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), Some(sword));
    assert!(f.world.get(c).unwrap().inventory.contains(&bow));
    assert!(f.world.get(ammo).is_none());
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
}

/// `UnequipItem` (`CCCreature::Unequip` 0x006B7690) of the bow moves it to the backpack, its remove callback (0x00797E20)
/// destroying the made ammunition.
#[test]
fn equipment_on_item_removed_0x00797e20_runs_for_a_scripts_unequip_of_the_launcher() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.unequip(c, bow));
    assert!(f.world.get(c).unwrap().inventory.contains(&bow));
    assert!(f.world.get(ammo).is_none());
}

/// `Equipment::OnItemRemoved` (0x00797E20): a part split off a worn stack (the record's byte +0x30, set at 0x00761AB6) is
/// no on-unequip though the stack is in the active set (JNZ at 0x00797E5B): the stack stays worn and no UNEQUIP is raised.
/// The ammunition step still runs for the copy (0x00797E6C on): its `Ammo` not 0, the set's made ammunition is destroyed.
#[test]
fn equipment_on_item_removed_0x00797e20_a_split_off_part_unequips_nothing_and_still_destroys_the_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let ammo = bow_in_set(&mut w, &data, c, 0);
    let bow = in_slot(&w, c, SLOT_MAIN, 0).unwrap();
    w.get_mut(bow).unwrap().item.as_mut().unwrap().stack = 3;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.remove_item(bow, 1), 1);
    let log = f.log.clone();
    assert_eq!(sent(&w, EVENT_UNEQUIP, c), 0, "{log:?}");
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), Some(bow));
    assert_eq!(w.get(bow).unwrap().item.as_ref().unwrap().stack, 2);
    assert!(w.get(ammo).is_none());
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, 0), None);
}

/// `Equipment::GetSetCount` (0x007977B0): a creature's equipment has two weapon sets (its set array's length,
/// 0x007977BA..0x007977BF). A sword goes into each, each set keeps its own, and a switch to the last set (below the count,
/// `SwitchToSet` 0x0079780C) makes it the active one.
#[test]
fn get_set_count_0x007977b0_a_creature_has_two_weapon_sets() {
    assert_eq!(SETS, 2);
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let first = made(&mut w, 2);
    let second = made(&mut w, 2);
    assert!(equip_in_set(&mut w, &data, c, first, 0));
    assert!(equip_in_set(&mut w, &data, c, second, SETS - 1));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), Some(first));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, SETS - 1), Some(second));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, SETS - 1);
    assert_eq!(active_set(f.world, c), SETS - 1);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&second));
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), Some(first));
}

/// `Equipment::Equipment` (0x00798C60): a new creature's equipment is empty, every one of its slots in both sets (the
/// SlotItemLocation and the sets made fresh, 0x00798D0A, 0x00798D1B, 0x00798D44).
#[test]
fn equipment_0x00798c60_a_new_creatures_equipment_is_empty() {
    let mut w = World::default();
    let c = creature(&mut w);
    let o = w.get(c).unwrap();
    assert!(o.equipped.is_empty());
    assert!(o.weapon_sets.is_empty());
    for set in 0..SETS {
        for slot in 0..super::equipment::EQUIPMENT_SLOTS {
            assert_eq!(in_slot(&w, c, slot, set), None);
        }
    }
}

/// `Equipment::Equipment` (0x00798C60): the active set's attribute (+0x10) is built from 0 (0x00798CE3..0x00798CEB), so a
/// new creature's active set is 0, and an item equipped with the set -1 goes to set 0.
#[test]
fn equipment_0x00798c60_the_active_set_starts_at_0() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    assert_eq!(active_set(&w, c), 0);
    let sword = made(&mut w, 2);
    assert!(equip_in_set(&mut w, &data, c, sword, -1));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), Some(sword));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 1), None);
}

/// `Equipment::Equipment` (0x00798C60): the equipment has the slots 0 to 19 and no more (`AddSlot` for 0..0x14,
/// 0x00798D30..0x00798D3E). An item choosing its own slot (`FindLocationFor` 0x00797EC0) finds the last of them, and finds
/// none for an item that fits only the slot past them.
#[test]
fn equipment_0x00798c60_has_the_slots_0_to_19_and_no_more() {
    let slots = super::equipment::EQUIPMENT_SLOTS;
    let mut data = Tables::new();
    // Base item 201 fits the last slot alone, 202 the slot past the last alone.
    data.ints
        .insert((BITM_BASE, "equippableslots".into(), 201), 1 << (slots - 1));
    data.ints.insert((BITM_BASE, "equippableslots".into(), 202), 1 << slots);
    let (mut w, c) = rigged(&data);
    let last = made(&mut w, 201);
    let past = made(&mut w, 202);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, last), Some((slots - 1, 0)));
    assert_eq!(f.find_location_for(c, past), None);
}

/// `Equipment::Equipment` (0x00798C60): the equipment has two weapon sets (the resize to 2 at 0x00798D40), each holding its
/// own: a sword put in set 1 while set 0 is active is in set 1 alone, and one put in set 0 does not displace it.
#[test]
fn equipment_0x00798c60_has_two_weapon_sets_each_with_its_own_items() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let first = made(&mut w, 2);
    let second = made(&mut w, 2);
    assert!(equip_in_set(&mut w, &data, c, second, 1));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 1), Some(second));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), None);
    assert!(equip_in_set(&mut w, &data, c, first, 0));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), Some(first));
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 1), Some(second));
}

/// `Equipment::GetSetCount` (0x007977B0) as its callers read it: a set not below the count is no set. `SwitchToSet`
/// (0x0079780C) refuses a switch to it, `ForScript_SwitchWeaponSet` (0x006A8FA0) refuses one to -5 (compared unsigned)
/// and takes -1 as the set after the active one, wrapping past the last; a lookup with such a set (`GetItemAt` 0x00797C00)
/// reads the active set.
#[test]
fn get_set_count_0x007977b0_a_set_not_below_the_count_is_no_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let first = made(&mut w, 2);
    let second = made(&mut w, 2);
    assert!(equip_in_set(&mut w, &data, c, first, 0));
    assert!(equip_in_set(&mut w, &data, c, second, 1));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, SETS);
    assert_eq!(active_set(f.world, c), 0);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&first));
    super::switch_weapon_set(&mut f, c, SETS);
    super::switch_weapon_set(&mut f, c, -5);
    assert_eq!(active_set(f.world, c), 0);
    // A set number not below the count names the active set.
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, SETS), Some(first));
    assert_eq!(resolve_set(f.world, c, SETS), 0);
    assert_eq!(resolve_set(f.world, c, -1), 0);
    // -1 is the next set, wrapping from the last back to 0.
    super::switch_weapon_set(&mut f, c, -1);
    assert_eq!(active_set(f.world, c), 1);
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, SETS), Some(second));
    super::switch_weapon_set(&mut f, c, -1);
    assert_eq!(active_set(f.world, c), 0);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&first));
}

#[test]
fn equipped_items_scaled_to_a_level() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots_on = |w: &mut World, who: u32| {
        let made = call(
            w,
            &data,
            who,
            CREATE_ITEM_ON_OBJECT,
            &[r("scaling_boots"), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(boots)] = made[..] else { panic!() };
        boots
    };
    let boots = boots_on(&mut w, c);
    let material = |w: &mut World| call(w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]);
    // Not worn: not scaled (but ItemsScaled set).
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(1)]);
    assert_eq!(material(&mut w), [I(60)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    // Level 2: column 0, Material1, material type 82, its armour 0.75; 3 to 5 Material2, 60
    // again; 22 Material8.
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(2)]);
    assert_eq!(material(&mut w), [I(82)]);
    assert!((armour(&w, c) - 0.75).abs() < 1e-6);
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(5)]);
    assert_eq!(material(&mut w), [I(60)]);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(1)]);
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(22)]);
    assert_eq!(material(&mut w), [I(60)]);
    // Level 24 or more: the column past 7, nothing. Level 0 once scaled: nothing.
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(1)]);
    for level in [0, 24, 40] {
        call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(level)]);
        assert_eq!(material(&mut w), [I(82)]);
    }
    // Level -1: none with no AREA_ID; else the area's TargetLevel, 7 (Material3, 60 here).
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(-1)]);
    assert_eq!(material(&mut w), [I(82)]);
    let area = w.get(c).unwrap().area;
    w.get_mut(area).unwrap().locals.ints.insert("AREA_ID".into(), 54);
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(-1)]);
    assert_eq!(material(&mut w), [I(60)]);
    assert!((armour(&w, c) - 0.9).abs() < 1e-6);
    // A non-combatant is not scaled, nor a party member (the hero).
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(1)]);
    w.get_mut(c).unwrap().state.insert("combatant", 1);
    call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(5)]);
    assert_eq!(material(&mut w), [I(82)]);
    let hero = w.hero();
    let theirs = boots_on(&mut w, hero);
    call(&mut w, &data, hero, EQUIP_ITEM, &[O(hero), O(theirs), I(6), I(-1)]);
    call(&mut w, &data, hero, SCALE_EQUIPPED_ITEMS, &[O(hero), I(1)]);
    assert_eq!(call(&mut w, &data, hero, GET_ITEM_MATERIAL_TYPE, &[O(theirs)]), [I(60)]);
    // An item whose base item does not show its material is not scaled.
    let mut plain = data;
    plain.ints.insert((BITM_BASE, "showmaterial".into(), 1), 0);
    let mut w2 = World::default();
    let c2 = creature(&mut w2);
    let made = call(
        &mut w2,
        &plain,
        c2,
        CREATE_ITEM_ON_OBJECT,
        &[r("scaling_boots"), O(c2), I(1), s(""), I(0), I(1)],
    );
    let [O(b2)] = made[..] else { panic!() };
    call(&mut w2, &plain, c2, EQUIP_ITEM, &[O(c2), O(b2), I(6), I(-1)]);
    call(&mut w2, &plain, c2, SCALE_EQUIPPED_ITEMS, &[O(c2), I(1)]);
    assert_eq!(call(&mut w2, &plain, c2, GET_ITEM_MATERIAL_TYPE, &[O(b2)]), [I(60)]);
}

/// A creature (in its own area) wearing the scaling boots (progression 45, made of 60) in slot 6, from `Tables::new`.
fn scaling_boots_worn(w: &mut World, data: &Tables) -> (u32, u32) {
    let c = creature(w);
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("scaling_boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    call(w, data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    (c, boots)
}

/// Runs SCALE_EQUIPPED_ITEMS with the cells given, the first on top of the stack; answers the run's result and what it left.
fn run_scale(
    w: &mut World,
    data: &Tables,
    caller: u32,
    args: &[Value],
) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: SCALE_EQUIPPED_ITEMS,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(w);
    f.data = Some(data);
    let result = machine.run(&script, &mut f);
    (result, machine.stack().to_vec())
}

/// SCALEEQUIPPEDITEMS (0x006664D0): the object is popped first (0x006664E6), then the level (0x00666504); the creature's boots
/// take level 2's Material1, 82.
#[test]
fn scale_equipped_items_0x006664d0_pops_the_object_then_the_level() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    let (result, _) = run_scale(&mut w, &data, c, &[O(c), I(2)]);
    assert!(result.is_ok());
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(82)]);
    assert!(w.get(c).unwrap().creature.items_scaled);
}

/// SCALEEQUIPPEDITEMS (0x006664D0): a top cell that is not an object fails the command (-639, 0x006664EF) before the level
/// is popped; a level cell that is not an int fails it too (0x0066650B). Neither scales anything nor sets ItemsScaled.
#[test]
fn scale_equipped_items_0x006664d0_a_failed_pop_fails_with_nothing_scaled() {
    let data = Tables::new();
    for args in [[I(2), I(2)], [O(0), F(2.0)]] {
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        let args = args.map(|v| if v == O(0) { O(c) } else { v });
        let (result, _) = run_scale(&mut w, &data, c, &args);
        assert!(result.is_err(), "{args:?}");
        assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
        assert!(!w.get(c).unwrap().creature.items_scaled);
    }
}

/// SCALEEQUIPPEDITEMS (0x006664D0): past the pops it returns 0 (0x00666546) and pushes nothing, scaled or not.
#[test]
fn scale_equipped_items_0x006664d0_returns_0_and_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = scaling_boots_worn(&mut w, &data);
    for level in [2, 40] {
        let (result, stack) = run_scale(&mut w, &data, c, &[O(c), I(level)]);
        assert!(result.is_ok());
        assert!(stack.is_empty(), "{stack:?}");
    }
}

/// SCALEEQUIPPEDITEMS (0x006664D0): an id no object has (GetObjectById null, 0x00666522) does nothing and does not fail.
#[test]
fn scale_equipped_items_0x006664d0_no_object_does_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    let (result, stack) = run_scale(&mut w, &data, c, &[O(OBJECT_INVALID), I(2)]);
    assert!(result.is_ok() && stack.is_empty());
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
    assert!(!w.get(c).unwrap().creature.items_scaled);
}

/// SCALEEQUIPPEDITEMS (0x006664D0): an object that is not a creature (its creature cast, vtable +0x10, null at 0x0066652F)
/// does nothing: neither a placeable nor the item itself is scaled, and the wearer's boots stay as they are.
#[test]
fn scale_equipped_items_0x006664d0_a_non_creature_does_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for target in [chest, boots] {
        let (result, stack) = run_scale(&mut w, &data, c, &[O(target), I(2)]);
        assert!(result.is_ok() && stack.is_empty());
        assert!(!w.get(target).unwrap().creature.items_scaled);
    }
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
    assert!(!w.get(c).unwrap().creature.items_scaled);
}

/// `CCItem::GetShowMaterial` (0x00752C80): any ShowMaterial not 0 shows the material (`SETNZ` at 0x00752C88), 2 as well as 1;
/// a base item with no ShowMaterial cell reads 0 (the default stored before the read, 0x00754830) and is not scaled.
#[test]
fn get_show_material_0x00752c80_any_value_but_0_shows_and_a_missing_cell_does_not() {
    /// Fixture: the scaling boots' base item (light boots, `Tables::new`).
    const BOOTS: i32 = 1;
    let scaled = |show: Option<i32>| {
        let mut data = Tables::new();
        let key = (BITM_BASE, "showmaterial".to_string(), BOOTS);
        match show {
            Some(v) => _ = data.ints.insert(key, v),
            None => _ = data.ints.remove(&key),
        }
        let mut w = World::default();
        let c = creature(&mut w);
        let made = call(
            &mut w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("scaling_boots"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(boots)] = made[..] else { panic!() };
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
        // Level 2: Material1 of progression 45, material type 82 (the boots are made of 60).
        call(&mut w, &data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(2)]);
        call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)])
    };
    assert_eq!(scaled(Some(2)), [I(82)]);
    assert_eq!(scaled(None), [I(60)]);
}

/// Boots (light boots, base 1, material type 60: materialtypes' Material 2) made on a fresh creature, with the item's
/// material type first set to `material_type`, then worn in slot 6.
fn boots_worn_of(w: &mut World, data: &Tables, material_type: i32) -> (u32, u32) {
    let c = creature(w);
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    w.get_mut(boots).unwrap().item.as_mut().unwrap().material = material_type;
    assert_eq!(call(w, data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]), [I(1)]);
    (c, boots)
}

fn modifier_of(w: &World, c: u32, p: i32) -> Option<f32> {
    w.get(c)
        .map(|o| o.properties.value(p, crate::world::properties::MODIFIER))
        .as_ref()
        .copied()
}

fn stat_define(data: &mut Tables, row: i32, property: i32, label: &str) {
    data.ints
        .insert((ITEM_STAT_DEFINES, "creatureprop".into(), row), property);
    data.strings
        .insert((ITEM_STAT_DEFINES, "label".into(), row), label.into());
}

/// `ApplyItemStats` (0x0071B3C0) at the scale 1 on equip and -1 on unequip: the boots' armour (itemstats 0.75 times
/// leather's materialrules 1.2) goes on the wearer's modifier and comes off again to 0.
#[test]
fn apply_item_stats_0x0071b3c0_equip_adds_and_unequip_takes_off_the_same() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, boots) = boots_worn_of(&mut w, &data, 60);
    assert!((modifier_of(&w, c, 11).unwrap() - 0.9).abs() < 1e-6);
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert!(modifier_of(&w, c, 11).unwrap().abs() < 1e-6);
}

/// 0x0071B4D2: a row whose CreatureProp is 0 adds nothing; a negative CreatureProp is not skipped (only 0 is tested).
#[test]
fn apply_item_stats_0x0071b3c0_skips_only_a_creature_prop_of_0() {
    let mut data = Tables::new();
    stat_define(&mut data, 4, 0, "Speed");
    stat_define(&mut data, 5, -2, "Speed");
    data.floats.insert((ITEM_STATS, "speed".into(), 1), 3.0);
    let mut w = World::default();
    let (c, boots) = boots_worn_of(&mut w, &data, 60);
    // The negative property is applied (only 0 is skipped); a creature holds no property of a negative id, so the
    // modifier lands nowhere and reads 0 (the routing compares the id unsigned).
    let applied = &w.get(boots).unwrap().item.as_ref().unwrap().applied;
    assert!(applied.iter().any(|&(p, v)| p == -2 && v == 3.0), "{applied:?}");
    assert!(applied.iter().all(|(p, _)| *p != 0), "{applied:?}");
    assert_eq!(modifier_of(&w, c, -2), Some(0.0));
}

/// 0x0071B500..0x0071B54D: the column is the row's Label lowercased (`String::ToLowerAscii`), at the base item's row.
#[test]
fn apply_item_stats_0x0071b3c0_reads_itemstats_by_the_lowercased_label() {
    let mut data = Tables::new();
    stat_define(&mut data, 4, 30, "SPEED");
    data.floats.insert((ITEM_STATS, "speed".into(), 1), 4.0);
    // Another base item's row holds another amount: the row is the item's base item (0x0071B534).
    data.floats.insert((ITEM_STATS, "speed".into(), 2), 9.0);
    let mut w = World::default();
    let (c, _) = boots_worn_of(&mut w, &data, 60);
    assert_eq!(modifier_of(&w, c, 30), Some(4.0));
}

/// 0x0071B52A: an itemstats cell that cannot be read, or a row with no Label, is 0, and the modifier is still updated by 0.
#[test]
fn apply_item_stats_0x0071b3c0_an_unread_stat_still_updates_by_0() {
    let mut data = Tables::new();
    stat_define(&mut data, 4, 31, "Nothing");
    data.ints.insert((ITEM_STAT_DEFINES, "creatureprop".into(), 5), 32);
    let mut w = World::default();
    let (c, boots) = boots_worn_of(&mut w, &data, 60);
    assert_eq!(modifier_of(&w, c, 31), Some(0.0));
    assert_eq!(modifier_of(&w, c, 32), Some(0.0));
    let applied = &w.get(boots).unwrap().item.as_ref().unwrap().applied;
    assert!(
        applied.contains(&(31, 0.0)) && applied.contains(&(32, 0.0)),
        "{applied:?}"
    );
}

/// 0x0071B493..0x0071B569: the amount is times materialrules at the row of materialtypes' Material for the item's material
/// type, in the stat's column.
#[test]
fn apply_item_stats_0x0071b3c0_multiplies_by_the_materials_rule() {
    let mut data = Tables::new();
    data.ints.insert((MATERIAL_TYPES, "material".into(), 70), 3);
    data.floats.insert((MATERIAL_RULES, "armor".into(), 3), 2.0);
    let mut w = World::default();
    let (c, _) = boots_worn_of(&mut w, &data, 70);
    assert!((modifier_of(&w, c, 11).unwrap() - 1.5).abs() < 1e-6);
}

/// 0x0071B486: materialtypes' Material of 0, or none, still reads materialrules' row 0, which `GetItemStat` (0x00753CE0)
/// does not.
#[test]
fn apply_item_stats_0x0071b3c0_reads_materialrules_row_0_for_no_material() {
    let mut data = Tables::new();
    data.floats.insert((MATERIAL_RULES, "armor".into(), 0), 2.0);
    // 82: materialtypes' Material 0; 77: no materialtypes row.
    for material_type in [82, 77] {
        let mut w = World::default();
        let (c, boots) = boots_worn_of(&mut w, &data, material_type);
        assert!((modifier_of(&w, c, 11).unwrap() - 1.5).abs() < 1e-6, "{material_type}");
        assert_eq!(call(&mut w, &data, c, GET_ITEM_STAT, &[O(boots), I(1)]), [F(0.75)]);
    }
}

/// 0x0071B555..0x0071B57A: a multiplier that cannot be read is 1, one at or below 0 is made 1, a positive one is used.
#[test]
fn apply_item_stats_0x0071b3c0_a_missing_or_non_positive_multiplier_is_1() {
    for (rule, want) in [
        (None, 0.75),
        (Some(0.0), 0.75),
        (Some(-3.0), 0.75),
        (Some(0.5), 0.375),
        (Some(1.2), 0.9),
    ] {
        let mut data = Tables::new();
        let key = (MATERIAL_RULES, "armor".to_string(), 2);
        match rule {
            Some(v) => _ = data.floats.insert(key, v),
            None => _ = data.floats.remove(&key),
        }
        let mut w = World::default();
        let (c, _) = boots_worn_of(&mut w, &data, 60);
        assert!((modifier_of(&w, c, 11).unwrap() - want).abs() < 1e-6, "{rule:?}");
    }
}

/// 0x0071B582: each modifier goes through `AddModifier` (0x0071B2D0) with the flag 1, so an item whose stat takes the
/// wearer's health from above 0 to 0 kills it with the death effect (`OnHealthChanged` 0x006BC4B0).
#[test]
fn apply_item_stats_0x0071b3c0_adds_with_the_flag_1() {
    use crate::world::properties::definitions::Row;
    use crate::world::properties::definitions::Rows;
    use crate::world::properties::property::Kind;
    use crate::world::properties::{BASE, CURRENT};
    let mut data = Tables::new();
    stat_define(&mut data, 4, crate::game::combat::HEALTH, "Vitality");
    data.floats.insert((ITEM_STATS, "vitality".into(), 1), -60.0);
    let mut rows = Rows::new();
    rows.insert(
        crate::game::combat::HEALTH,
        Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    let mut w = World::default();
    w.set_property_rows(rows);
    let c = creature(&mut w);
    let mut f = Functions::new(&mut w);
    f.set_property(c, crate::game::combat::HEALTH, BASE, 50.0);
    f.set_property(c, crate::game::combat::HEALTH, CURRENT, 50.0);
    let made = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    let deaths = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
        .count();
    assert_eq!(deaths, 1);
}

/// 0x0071B4B1..0x0071B5CB: the rows in itemstatdefines' order, one modifier each: the boots' Armor (row 1, property 11)
/// then Defense (row 3, property 10, 0 for boots), Damage (row 2, CreatureProp 0) left out.
#[test]
fn apply_item_stats_0x0071b3c0_takes_the_rows_in_order() {
    let data = Tables::new();
    let mut w = World::default();
    let (_, boots) = boots_worn_of(&mut w, &data, 60);
    let applied = &w.get(boots).unwrap().item.as_ref().unwrap().applied;
    assert_eq!(applied.len(), 2, "{applied:?}");
    assert_eq!(applied[0].0, 11);
    assert!((applied[0].1 - 0.9).abs() < 1e-6);
    assert_eq!(applied[1], (10, 0.0));
}

/// `ForScript_SetItemMaterialType` (0x00756540) calls it at -1 with the old material (0x007565A3) and at 1 with the new
/// (0x007565D8): the wearer's modifier ends at the new material's amount alone, and the unequip after takes all of it off.
#[test]
fn apply_item_stats_0x0071b3c0_a_material_change_swaps_the_old_amount_for_the_new() {
    let mut data = Tables::new();
    data.ints.insert((MATERIAL_TYPES, "material".into(), 70), 3);
    data.floats.insert((MATERIAL_RULES, "armor".into(), 3), 2.0);
    let mut w = World::default();
    let (c, boots) = boots_worn_of(&mut w, &data, 60);
    assert!((modifier_of(&w, c, 11).unwrap() - 0.9).abs() < 1e-6);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(70)]);
    assert!((modifier_of(&w, c, 11).unwrap() - 1.5).abs() < 1e-6);
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert!(modifier_of(&w, c, 11).unwrap().abs() < 1e-6);
}

/// `ForScript_SetItemMaterialType` (0x00756540) sets the item's MaterialType (+0x4FC, its setter slot 0x54 at 0x007565BE)
/// whoever holds it: an item no one holds, one in a chest and one in a creature's backpack alike.
#[test]
fn set_item_material_type_0x00756540_sets_the_material_whoever_holds_the_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let loose = made(&mut w, 2);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let in_chest = made(&mut w, 2);
    w.get_mut(in_chest).unwrap().item.as_mut().unwrap().owner = chest;
    w.get_mut(chest).unwrap().inventory.push(in_chest);
    let carried = made(&mut w, 2);
    w.get_mut(carried).unwrap().item.as_mut().unwrap().owner = c;
    w.get_mut(c).unwrap().inventory.push(carried);
    for (item, material) in [(loose, 7), (in_chest, 8), (carried, 9)] {
        call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(item), I(material)]);
        assert_eq!(material_of(&mut w, &data, c, item), material);
    }
}

/// `ApplyItemStats` runs only for a wearer (`TEST ESI, ESI` at 0x00756587 and 0x007565C0): boots carried in the backpack
/// change no creature's armour when their material changes.
#[test]
fn set_item_material_type_0x00756540_an_unworn_item_changes_no_stats() {
    let mut data = Tables::new();
    data.ints.insert((MATERIAL_TYPES, "material".into(), 70), 3);
    data.floats.insert((MATERIAL_RULES, "armor".into(), 3), 2.0);
    let mut w = World::default();
    let c = creature(&mut w);
    let made = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    let before = modifier_of(&w, c, 11).unwrap_or(0.0);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(70)]);
    assert_eq!(material_of(&mut w, &data, c, boots), 70);
    assert!((modifier_of(&w, c, 11).unwrap_or(0.0) - before).abs() < 1e-6);
}

/// A worn item in an appearance slot (the main hand, inventory slot 0, appearance slot 3) has `RecheckWeaponsDrawn(1, 1)`
/// run after the appearance is set (0x00756634): forced, a template that is drawn raises its draws at once.
#[test]
fn set_item_material_type_0x00756540_rechecks_the_weapons_drawn_for_an_appearance_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
    assert!(!w.get(c).unwrap().creature.combat.main_hand_drawn());
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert!(w.get(c).unwrap().creature.combat.main_hand_drawn());
}

/// An inventory slot `SlotOfInventorySlot` (0x007480D0) maps to no appearance slot (3) fails the `JNC` at 0x0075660A: no
/// appearance slot takes the material, and the weapons drawn are not rechecked.
#[test]
fn set_item_material_type_0x00756540_a_slot_with_no_appearance_slot_leaves_the_appearance() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    let worn = made(&mut w, 2);
    w.get_mut(worn).unwrap().item.as_mut().unwrap().owner = c;
    w.get_mut(c).unwrap().equipped.insert(3, worn);
    w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
    let looks = w.get(c).unwrap().creature.slot_looks;
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(worn), I(5)]);
    assert_eq!(material_of(&mut w, &data, c, worn), 5);
    assert_eq!(w.get(c).unwrap().creature.slot_looks, looks);
    assert!(!w.get(c).unwrap().creature.combat.main_hand_drawn());
}

/// The rune slots are resized to `GetRuneSlotCount` (0x00753D90) for the new material (0x007566B3): slots added are empty
/// (-1, the `PUSH -0x1` at 0x007566A1); where the count is the one the item has (`JZ` at 0x0075664E) the slots and the rune
/// in them stay.
#[test]
fn set_item_material_type_0x00756540_grows_the_rune_slots_empty_and_keeps_an_unchanged_count() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "runecount".into(), 2), 0);
    data.ints.insert((MATERIAL_TYPES, "material".into(), 60), 5);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 5), 2);
    let mut w = World::default();
    let sword = made(&mut w, 2);
    let rune = made(&mut w, 102);
    w.get_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.item(sword).unwrap().runes.is_empty());
    f.set_material(sword, 60);
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    f.item_mut(sword).unwrap().runes[0] = rune;
    f.set_material(sword, 60);
    assert_eq!(f.item(sword).unwrap().runes, [rune, OBJECT_INVALID]);
    assert!(f.world.get(rune).is_some());
}

/// The scaling boots' progression row in `Tables::new`'s ts_material.
const BOOTS_PROGRESS: i32 = 45;
/// The material the scaling boots are made of (`Tables::new`).
const BOOTS_MADE_OF: i32 = 60;

/// `Tables::new` with ts_material's row 45 giving column k (Material<k>) material type 100 + k.
fn columned_tables() -> Tables {
    let mut data = Tables::new();
    for k in 1..=8 {
        data.ints
            .insert((TS_MATERIAL, format!("material{k}"), BOOTS_PROGRESS), 100 + k);
    }
    data
}

/// `ScriptCommand::GETITEMMATERIALTYPE` 0x00669F20: an item answers its material, the attribute at +0x4FC (0x00669F64):
/// the one it was made with, then the one SetItemMaterialType gave it.
#[test]
fn script_command_getitemmaterialtype_0x00669f20_answers_the_items_material() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let made = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("scaling_boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(82)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(82)]);
}

/// `ScriptCommand::GETITEMMATERIALTYPE` 0x00669F20: an object `GetItemById` 0x005D5870 does not answer (a creature, an area,
/// OBJECT_INVALID) gives the 0 ESI was set to at 0x00669F35 (JZ at 0x00669F5C), one int pushed (0x00669F72).
#[test]
fn script_command_getitemmaterialtype_0x00669f20_answers_0_for_what_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(o)]), [I(0)]);
    }
}

/// `ScriptCommand::GETITEMMATERIALPROGRESSION` 0x0066A060: an item answers its material progression, the attribute at
/// +0x50C (0x0066A0A4), as it stands: the template's (45 for the scaling boots), then whatever it is changed to.
#[test]
fn script_command_getitemmaterialprogression_0x0066a060_answers_the_items_progression() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = boots_with_runes(&mut w, &data, c, Vec::new());
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_MATERIAL_PROGRESSION, &[O(boots)]),
        [I(45)]
    );
    w.get_mut(boots).unwrap().item.as_mut().unwrap().material_progress = 7;
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_MATERIAL_PROGRESSION, &[O(boots)]),
        [I(7)]
    );
}

/// `ScriptCommand::GETITEMMATERIALPROGRESSION` 0x0066A060: what `GetItemById` 0x005D5870 does not answer (a creature, an
/// area, OBJECT_INVALID) gives the 0 ESI was set to at 0x0066A075 (JZ at 0x0066A09C), one int pushed (0x0066A0B2).
#[test]
fn script_command_getitemmaterialprogression_0x0066a060_answers_0_for_what_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_PROGRESSION, &[O(o)]), [I(0)]);
    }
}

/// A creature holding a sword (StackSize 1) and a stack of `count` arrows (StackSize 99).
fn sword_and_arrows(data: &Tables, count: i32) -> (World, u32, u32, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    let [O(sword)] = call(
        &mut w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    )[..] else {
        panic!()
    };
    let [O(arrows)] = call(
        &mut w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("arrows"), O(c), I(count), s(""), I(0), I(1)],
    )[..] else {
        panic!()
    };
    (w, c, sword, arrows)
}

/// `ScriptCommand::GetItemStackSizes` 0x0066A810: what `GetItemById` 0x005D5870 does not answer (a creature, an area,
/// OBJECT_INVALID) gives the 0 EDI was set to at 0x0066A81D (JZ at 0x0066A847), for both commands.
#[test]
fn get_item_stack_sizes_0x0066a810_answers_0_for_what_is_no_item() {
    let data = Tables::new();
    let (mut w, c, _, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    for command in [GET_MAX_ITEM_STACK_SIZE, GET_ITEM_STACK_SIZE] {
        for o in [c, area, OBJECT_INVALID] {
            assert_eq!(call(&mut w, &data, c, command, &[O(o)]), [I(0)]);
        }
    }
}

/// `ScriptCommand::GetItemStackSizes` 0x0066A810: an item `IsStackable` 0x00753C60 refuses gives 1 (0x0066A878) for both
/// commands, whatever stack it carries: one whose StackSize is 1, and made ammunition though its StackSize is 99.
#[test]
fn get_item_stack_sizes_0x0066a810_answers_1_for_an_item_that_does_not_stack() {
    let data = Tables::new();
    let (mut w, c, sword, arrows) = sword_and_arrows(&data, 40);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().stack = 5;
    w.get_mut(arrows).unwrap().item.as_mut().unwrap().made = true;
    for command in [GET_MAX_ITEM_STACK_SIZE, GET_ITEM_STACK_SIZE] {
        for item in [sword, arrows] {
            assert_eq!(call(&mut w, &data, c, command, &[O(item)]), [I(1)]);
        }
    }
}

/// `ScriptCommand::GetItemStackSizes` 0x0066A810: GetMaxItemStackSize (299, `CMP 0x12B` at 0x0066A854) on an item that
/// stacks gives its StackSize (`CCItem::GetMaxStackSize` 0x00753070), not the stack it carries.
#[test]
fn get_item_stack_sizes_0x0066a810_max_is_the_stack_size() {
    let data = Tables::new();
    let (mut w, c, _, arrows) = sword_and_arrows(&data, 40);
    assert_eq!(call(&mut w, &data, c, GET_MAX_ITEM_STACK_SIZE, &[O(arrows)]), [I(99)]);
}

/// `ScriptCommand::GetItemStackSizes` 0x0066A810: GetItemStackSize (300) on an item that stacks gives the stack it carries
/// (the attribute at +0x5F0, 0x0066A86F), not its maximum.
#[test]
fn get_item_stack_sizes_0x0066a810_size_is_the_stack_carried() {
    let data = Tables::new();
    let (mut w, c, _, arrows) = sword_and_arrows(&data, 40);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(40)]);
    w.get_mut(arrows).unwrap().item.as_mut().unwrap().stack = 7;
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(7)]);
}

/// `ScriptCommand::GetItemStackSizes` 0x0066A810: one object popped (0x0066A81F), one int pushed (0x0066A884): a value below
/// it is left as it was, and the item is unchanged.
#[test]
fn get_item_stack_sizes_0x0066a810_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let (mut w, c, _, arrows) = sword_and_arrows(&data, 40);
    for (command, answer) in [(GET_MAX_ITEM_STACK_SIZE, 99), (GET_ITEM_STACK_SIZE, 40)] {
        assert_eq!(
            call_over(&mut w, &data, c, command, Some(I(77)), &[O(arrows)]),
            [I(77), I(answer)]
        );
    }
    assert_eq!(w.get(arrows).unwrap().item.as_ref().unwrap().stack, 40);
}

/// `ScriptCommand::GETITEMVALUE` 0x0066BD00: an item answers the Cost it carries (+0x5A8, read at 0x0066BD36) as it
/// stands, whatever it was set to.
#[test]
fn script_command_getitemvalue_0x0066bd00_answers_the_items_cost() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    for cost in [7, 1234] {
        w.get_mut(sword).unwrap().item.as_mut().unwrap().value = cost;
        assert_eq!(call(&mut w, &data, c, GET_ITEM_VALUE, &[O(sword)]), [I(cost)]);
    }
}

/// `ScriptCommand::GETITEMVALUE` 0x0066BD00: what `GetItemById` 0x005D5870 does not answer (a creature, an area,
/// OBJECT_INVALID) gives the 0 ESI was set to at 0x0066BD0D (JZ at 0x0066BD34).
#[test]
fn script_command_getitemvalue_0x0066bd00_answers_0_for_what_is_no_item() {
    let data = Tables::new();
    let (mut w, c, _, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(call(&mut w, &data, c, GET_ITEM_VALUE, &[O(o)]), [I(0)]);
    }
}

/// `ScriptCommand::GETITEMVALUE` 0x0066BD00: one object popped (0x0066BD0F), one int pushed (0x0066BD4A): a value below
/// it is left as it was, and the item's Cost is unchanged.
#[test]
fn script_command_getitemvalue_0x0066bd00_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().value = 25;
    assert_eq!(
        call_over(&mut w, &data, c, GET_ITEM_VALUE, Some(I(77)), &[O(sword)]),
        [I(77), I(25)]
    );
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().value, 25);
}

/// `ScriptCommand::ISITEMIRREMOVABLE` 0x0066BD70: an item answers its irremovable flag (+0x630, read at 0x0066BDA6,
/// MOVZX at 0x0066BDB1): 1 once SetItemIrremovable turns it on, 0 once it turns it off.
#[test]
fn script_command_isitemirremovable_0x0066bd70_answers_the_items_flag() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    assert_eq!(call(&mut w, &data, c, IS_ITEM_IRREMOVABLE, &[O(sword)]), [I(0)]);
    call(&mut w, &data, c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]);
    assert_eq!(call(&mut w, &data, c, IS_ITEM_IRREMOVABLE, &[O(sword)]), [I(1)]);
    call(&mut w, &data, c, SET_ITEM_IRREMOVABLE, &[O(sword), I(0)]);
    assert_eq!(call(&mut w, &data, c, IS_ITEM_IRREMOVABLE, &[O(sword)]), [I(0)]);
}

/// `ScriptCommand::ISITEMIRREMOVABLE` 0x0066BD70: what `GetItemById` 0x005D5870 does not answer (a creature, an area,
/// OBJECT_INVALID) gives the 0 ESI was set to at 0x0066BD7D (JZ at 0x0066BDA4).
#[test]
fn script_command_isitemirremovable_0x0066bd70_answers_0_for_what_is_no_item() {
    let data = Tables::new();
    let (mut w, c, _, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(call(&mut w, &data, c, IS_ITEM_IRREMOVABLE, &[O(o)]), [I(0)]);
    }
}

/// `ScriptCommand::ISITEMIRREMOVABLE` 0x0066BD70 reads the byte SetItemIrremovable stores, which its `SETNZ` at
/// 0x006654FD makes 0 or 1: a value of 5 or -1 reads back as 1.
#[test]
fn script_command_isitemirremovable_0x0066bd70_reads_any_nonzero_set_as_1() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    for v in [5, -1] {
        call(&mut w, &data, c, SET_ITEM_IRREMOVABLE, &[O(sword), I(0)]);
        call(&mut w, &data, c, SET_ITEM_IRREMOVABLE, &[O(sword), I(v)]);
        assert_eq!(call(&mut w, &data, c, IS_ITEM_IRREMOVABLE, &[O(sword)]), [I(1)]);
    }
}

/// `ScriptCommand::ISITEMIRREMOVABLE` 0x0066BD70: one object popped (0x0066BD7F), one int pushed (0x0066BDBB): a value
/// below it is left as it was, and the flag is unchanged.
#[test]
fn script_command_isitemirremovable_0x0066bd70_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    call(&mut w, &data, c, SET_ITEM_IRREMOVABLE, &[O(sword), I(1)]);
    assert_eq!(
        call_over(&mut w, &data, c, IS_ITEM_IRREMOVABLE, Some(I(77)), &[O(sword)]),
        [I(77), I(1)]
    );
    assert!(w.get(sword).unwrap().item.as_ref().unwrap().irremovable);
}

/// The backpack's default most slots, `ListItemLocation`'s 96 (0x007CAAE0).
const DEFAULT_SLOTS: i32 = crate::game::items::loot::BACKPACK_MAX as i32;

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: a creature outside the pool answers its own backpack's most slots
/// (+0xBF0, +0x8, +0x28, read at 0x0066C309): the default, then what SetMaxInventorySize set, the hero's left as it was.
#[test]
fn get_max_inventory_size_0x0066c2a0_answers_a_creatures_own_backpack_size() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, c) = (w.hero(), creature(&mut w));
    assert_eq!(
        call(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, &[O(c)]),
        [I(DEFAULT_SLOTS)]
    );
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(30), O(c)]);
    assert_eq!(call(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, &[O(c)]), [I(30)]);
    assert_eq!(
        call(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, &[O(hero)]),
        [I(DEFAULT_SLOTS)]
    );
}

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: a pool member's +0xBF0 is the party's Inventory, so a size set on the
/// hero is the follower's answer too.
#[test]
fn get_max_inventory_size_0x0066c2a0_a_pool_member_answers_the_partys_size() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, f) = (w.hero(), creature(&mut w));
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(1)]);
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(40), O(hero)]);
    assert_eq!(call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(f)]), [I(40)]);
}

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: OBJECT_INVALID (CMP at 0x0066C2CB) is the controlled creature
/// (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C2D5), not the hero: a controlled creature outside the pool answers its own.
#[test]
fn get_max_inventory_size_0x0066c2a0_invalid_is_the_controlled_creature() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, c) = (w.hero(), creature(&mut w));
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(30), O(c)]);
    w.party_state.selection.put(&[c]);
    assert_eq!(
        call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]),
        [I(30)]
    );
    w.party_state.selection.put(&[hero]);
    assert_eq!(
        call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]),
        [I(DEFAULT_SLOTS)]
    );
}

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: OBJECT_INVALID with none controlled is -1 (`OR EAX,-1` at 0x005D5CAE),
/// no creature, so the -1 ESI was set to at 0x0066C2AC, though the hero is there.
#[test]
fn get_max_inventory_size_0x0066c2a0_invalid_with_none_controlled_is_minus_1() {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    w.party_state.selection.put(&[]);
    assert_eq!(
        call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(OBJECT_INVALID)]),
        [I(-1)]
    );
}

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: what `GetCreatureById` 0x005D58C0 does not answer (an item, a placeable,
/// an area) is -1 (JZ at 0x0066C2EC).
#[test]
fn get_max_inventory_size_0x0066c2a0_answers_minus_1_for_what_is_no_creature() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for o in [sword, chest, area] {
        assert_eq!(call(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, &[O(o)]), [I(-1)]);
    }
}

/// `ScriptCommand::GETMAXINVENTORYSIZE` 0x0066C2A0: one object popped (0x0066C2B4), one int pushed (0x0066C31A): a value
/// below it is left as it was, and the size is unchanged.
#[test]
fn get_max_inventory_size_0x0066c2a0_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(30), O(c)]);
    assert_eq!(
        call_over(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, Some(I(77)), &[O(c)]),
        [I(77), I(30)]
    );
    assert_eq!(w.max_slots(c), 30);
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: a creature outside the pool has its own backpack's most slots set
/// (`ListItemLocation::SetMaxInventorySize` 0x007CA4F0 at 0x0066C3E2), GetMaxInventorySize's answer; the hero's is left.
#[test]
fn set_max_inventory_size_0x0066c340_sets_a_creatures_own_backpack_size() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, c) = (w.hero(), creature(&mut w));
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(30), O(c)]);
    assert_eq!(call(&mut w, &data, c, GET_MAX_INVENTORY_SIZE, &[O(c)]), [I(30)]);
    assert_eq!(w.max_slots(hero), DEFAULT_SLOTS);
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: the size clamped to 1..125: 125 or more is 125 (JGE at 0x0066C3A3,
/// 0x0066C3EF), 1 or less is 1 (JG at 0x0066C3A8, 0x0066C3AA); within, as given.
#[test]
fn set_max_inventory_size_0x0066c340_clamps_to_1_through_125() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    for (asked, set) in [
        (125, 125),
        (126, 125),
        (500, 125),
        (124, 124),
        (2, 2),
        (1, 1),
        (0, 1),
        (-7, 1),
    ] {
        call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(asked), O(c)]);
        assert_eq!(w.max_slots(c), set, "asked {asked}");
    }
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: a pool member's +0xBF0 is the party's Inventory: a size set through
/// the follower is the hero's too.
#[test]
fn set_max_inventory_size_0x0066c340_a_pool_member_sets_the_partys_size() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, f) = (w.hero(), creature(&mut w));
    call(&mut w, &data, hero, SET_FOLLOWER_STATE, &[O(f), I(1)]);
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(50), O(f)]);
    assert_eq!(call(&mut w, &data, hero, GET_MAX_INVENTORY_SIZE, &[O(hero)]), [I(50)]);
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: OBJECT_INVALID (CMP at 0x0066C389) is the controlled creature
/// (`GetControlledCreatureId` 0x005D5CA0 at 0x0066C394), not the hero: a controlled creature outside the pool is set.
#[test]
fn set_max_inventory_size_0x0066c340_invalid_is_the_controlled_creature() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, c) = (w.hero(), creature(&mut w));
    w.party_state.selection.put(&[c]);
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(30), O(OBJECT_INVALID)]);
    assert_eq!((w.max_slots(c), w.max_slots(hero)), (30, DEFAULT_SLOTS));
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: OBJECT_INVALID with none controlled is the -1 `GetControlledCreatureId`
/// answers (0x005D5CAE), no creature (JZ at 0x0066C3BF): nothing is set, the hero's included.
#[test]
fn set_max_inventory_size_0x0066c340_invalid_with_none_controlled_sets_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, c) = (w.hero(), creature(&mut w));
    w.party_state.selection.put(&[]);
    call(&mut w, &data, hero, SET_MAX_INVENTORY_SIZE, &[I(30), O(OBJECT_INVALID)]);
    assert_eq!((w.max_slots(c), w.max_slots(hero)), (DEFAULT_SLOTS, DEFAULT_SLOTS));
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: what `GetCreatureById` 0x005D58C0 does not answer (a placeable, an
/// item, an area) is left as it was (JZ at 0x0066C3BF).
#[test]
fn set_max_inventory_size_0x0066c340_leaves_what_is_no_creature() {
    let data = Tables::new();
    let (mut w, c, sword, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for o in [chest, sword, area] {
        let before = w.max_slots(o);
        call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(30), O(o)]);
        assert_eq!(w.max_slots(o), before);
    }
    assert_eq!(w.max_slots(c), DEFAULT_SLOTS);
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: the int popped first (0x0066C355), then the object (0x0066C37C), and
/// nothing pushed: a value below the two is left as it was.
#[test]
fn set_max_inventory_size_0x0066c340_pops_the_size_then_the_object_and_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(
        call_over(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, Some(I(77)), &[I(30), O(c)]),
        [I(77)]
    );
    assert_eq!(w.max_slots(c), 30);
}

/// `ScriptCommand::SETMAXINVENTORYSIZE` 0x0066C340: a size below the count drops nothing (0x007CA4F0 stores the attribute
/// alone): the items held stay, and the size reads as set.
#[test]
fn set_max_inventory_size_0x0066c340_below_the_count_drops_nothing() {
    let data = Tables::new();
    let (mut w, c, sword, arrows) = sword_and_arrows(&data, 40);
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    assert_eq!(w.max_slots(c), 1);
    let held = &w.get(c).unwrap().inventory;
    assert!(held.contains(&sword) && held.contains(&arrows));
}

/// Scaling boots (made of 60) in `c`'s pack, with the rune slots given.
fn boots_with_runes(w: &mut World, data: &Tables, c: u32, runes: Vec<u32>) -> u32 {
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("scaling_boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    w.get_mut(boots).unwrap().item.as_mut().unwrap().runes = runes;
    boots
}

/// `ScriptCommand::SETITEMMATERIALTYPE` 0x00669F90: an item with no rune slots has the material set
/// (`ForScript_SetItemMaterialType` 0x00756540 at 0x0066A043), and nothing is pushed.
#[test]
fn script_command_setitemmaterialtype_0x00669f90_sets_the_material_of_an_item_without_runes() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = boots_with_runes(&mut w, &data, c, Vec::new());
    let pushed = call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(82)]);
    assert!(pushed.is_empty(), "nothing pushed");
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(82)]);
}

/// `ScriptCommand::SETITEMMATERIALTYPE` 0x00669F90: one slot holding a rune (an entry not -1, the JNZ at 0x0066A033)
/// returns before the set, whichever slot it is; the material stays.
#[test]
fn script_command_setitemmaterialtype_0x00669f90_leaves_an_item_with_a_rune_attached() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let rune = w.add(ObjectType::Item, "rune", "rune", OBJECT_INVALID, Vec3::ZERO);
    for runes in [vec![rune, OBJECT_INVALID], vec![OBJECT_INVALID, rune]] {
        let boots = boots_with_runes(&mut w, &data, c, runes);
        let pushed = call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(82)]);
        assert!(pushed.is_empty());
        assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
    }
}

/// `ScriptCommand::SETITEMMATERIALTYPE` 0x00669F90: slots all empty (-1, OBJECT_INVALID) run the loop out
/// (0x0066A013..0x0066A03A) into the set, as no slots do.
#[test]
fn script_command_setitemmaterialtype_0x00669f90_sets_an_item_whose_rune_slots_are_all_empty() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = boots_with_runes(&mut w, &data, c, vec![OBJECT_INVALID; 3]);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(82)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(82)]);
}

/// `ScriptCommand::SETITEMMATERIALTYPE` 0x00669F90: an object `GetItemById` 0x005D5870 does not answer (a creature,
/// OBJECT_INVALID) changes nothing (JZ at 0x00669FEB) and nothing is pushed; an item beside it keeps its material.
#[test]
fn script_command_setitemmaterialtype_0x00669f90_changes_nothing_for_what_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = boots_with_runes(&mut w, &data, c, Vec::new());
    for o in [c, OBJECT_INVALID] {
        let pushed = call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(o), I(82)]);
        assert!(pushed.is_empty());
    }
    assert_eq!(call(&mut w, &data, c, GET_ITEM_MATERIAL_TYPE, &[O(boots)]), [I(60)]);
}

fn material_of(w: &mut World, data: &Tables, c: u32, item: u32) -> i32 {
    let [I(m)] = call(w, data, c, GET_ITEM_MATERIAL_TYPE, &[O(item)])[..] else {
        panic!()
    };
    m
}

fn scale(w: &mut World, data: &Tables, c: u32, level: i32) {
    call(w, data, c, SCALE_EQUIPPED_ITEMS, &[O(c), I(level)]);
}

fn set_area_id(w: &mut World, c: u32, id: i32) {
    let area = w.get(c).unwrap().area;
    w.get_mut(area).unwrap().locals.ints.insert("AREA_ID".into(), id);
}

/// A scaling boots item made on the creature and moved from its backpack straight into a slot of its active set.
fn boots_in_slot(w: &mut World, data: &Tables, c: u32, slot: i32) -> u32 {
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("scaling_boots"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!() };
    let o = w.get_mut(c).unwrap();
    o.inventory.retain(|i| *i != boots);
    o.equipped.insert(slot, boots);
    boots
}

/// 0x006A88F9..0x006A8904: ItemsScaled already set and a level of 0 does nothing, even where the area's TargetLevel would
/// give the boots a new material.
#[test]
fn scale_equipped_items_0x006a88f0_scaled_and_level_0_does_nothing() {
    let data = columned_tables();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    set_area_id(&mut w, c, 54);
    w.get_mut(c).unwrap().creature.items_scaled = true;
    scale(&mut w, &data, c, 0);
    assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF);
}

/// 0x006A8902: ItemsScaled already set does not stop a non-zero level, positive or negative.
#[test]
fn scale_equipped_items_0x006a88f0_scaled_still_takes_a_non_zero_level() {
    let data = columned_tables();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    w.get_mut(c).unwrap().creature.items_scaled = true;
    scale(&mut w, &data, c, 4);
    assert_eq!(material_of(&mut w, &data, c, boots), 102);
    // A negative level reads the area's TargetLevel (7: Material3).
    set_area_id(&mut w, c, 54);
    scale(&mut w, &data, c, -1);
    assert_eq!(material_of(&mut w, &data, c, boots), 103);
}

/// 0x006A890A: a combatant (Combatant +0xBD4 not 0) is not scaled and its ItemsScaled stays unset.
#[test]
fn scale_equipped_items_0x006a88f0_a_combatant_is_left_and_not_marked() {
    let data = columned_tables();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    w.get_mut(c).unwrap().state.insert("combatant", 1);
    scale(&mut w, &data, c, 2);
    assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF);
    assert!(!w.get(c).unwrap().creature.items_scaled);
}

/// 0x006A892D..0x006A8934: a party member (the hero) is not scaled and its ItemsScaled stays unset.
#[test]
fn scale_equipped_items_0x006a88f0_a_party_member_is_left_and_not_marked() {
    let data = columned_tables();
    let mut w = World::default();
    let hero = w.hero();
    assert!(crate::game::party::membership::in_party(&w, hero));
    let boots = boots_in_slot(&mut w, &data, hero, 6);
    scale(&mut w, &data, hero, 2);
    assert_eq!(material_of(&mut w, &data, hero, boots), BOOTS_MADE_OF);
    assert!(!w.get(hero).unwrap().creature.items_scaled);
}

/// 0x006A8945: ItemsScaled is set before anything else, where the call then ends with no AREA_ID, with a column out of
/// range, or with no items at all.
#[test]
fn scale_equipped_items_0x006a88f0_marks_scaled_even_where_nothing_changes() {
    let data = columned_tables();
    for level in [-1, 0, 24, 40, -3, 2] {
        let mut w = World::default();
        let c = creature(&mut w);
        scale(&mut w, &data, c, level);
        assert!(w.get(c).unwrap().creature.items_scaled, "level {level}");
    }
}

/// 0x006A8950..0x006A8960: a level of 0 or less where the area has no AREA_ID ends the call (`JLE 0x006a8a2c`) before the
/// areadata read at 0x006A8988.
#[test]
fn scale_equipped_items_0x006a88f0_no_area_id_and_no_level_does_nothing() {
    let mut data = columned_tables();
    // A TargetLevel in row 0 changes nothing: the call ends at 0x006A8960.
    data.ints.insert((TABLE_AREA_DATA, "targetlevel".into(), 0), 4);
    for level in [0, -1, -5] {
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        scale(&mut w, &data, c, level);
        assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF, "level {level}");
    }
}

/// 0x006A895E, 0x006A898F: a positive level is used as given, with or without an AREA_ID (`JG 0x006a898f` past the areadata
/// read at 0x006A8988).
#[test]
fn scale_equipped_items_0x006a88f0_a_positive_level_is_used_as_given() {
    let data = columned_tables();
    for area_id in [0, 54] {
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        set_area_id(&mut w, c, area_id);
        scale(&mut w, &data, c, 13);
        assert_eq!(material_of(&mut w, &data, c, boots), 105, "AREA_ID {area_id}");
    }
}

/// 0x006A8972..0x006A8988: a level of 0 or less takes areadata's TargetLevel in the area's AREA_ID row (54: 7, Material3).
#[test]
fn scale_equipped_items_0x006a88f0_no_level_takes_the_areas_target_level() {
    let data = columned_tables();
    for level in [0, -1, -30] {
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        set_area_id(&mut w, c, 54);
        scale(&mut w, &data, c, level);
        assert_eq!(material_of(&mut w, &data, c, boots), 103, "level {level}");
    }
}

/// 0x006A8968: a TargetLevel that cannot be read is -1, column 0 (-1 / 3 toward zero): Material1.
#[test]
fn scale_equipped_items_0x006a88f0_an_unread_target_level_is_minus_1() {
    let data = columned_tables();
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    set_area_id(&mut w, c, 99);
    scale(&mut w, &data, c, 0);
    assert_eq!(material_of(&mut w, &data, c, boots), 101);
}

/// 0x006A8993..0x006A89A1: the column is level / 3 toward zero, Material<column + 1>; -1 and -2 (from TargetLevel) are
/// column 0.
#[test]
fn scale_equipped_items_0x006a88f0_the_column_is_level_over_3_toward_zero() {
    for (target, want) in [
        (-2, 101),
        (-1, 101),
        (0, 101),
        (2, 101),
        (3, 102),
        (5, 102),
        (6, 103),
        (21, 108),
        (23, 108),
    ] {
        let mut data = columned_tables();
        data.ints.insert((TABLE_AREA_DATA, "targetlevel".into(), 54), target);
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        set_area_id(&mut w, c, 54);
        scale(&mut w, &data, c, 0);
        assert_eq!(material_of(&mut w, &data, c, boots), want, "TargetLevel {target}");
    }
    for (level, want) in [
        (1, 101),
        (3, 102),
        (8, 103),
        (9, 104),
        (12, 105),
        (15, 106),
        (18, 107),
        (22, 108),
    ] {
        let data = columned_tables();
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        scale(&mut w, &data, c, level);
        assert_eq!(material_of(&mut w, &data, c, boots), want, "level {level}");
    }
}

/// 0x006A89A3 (unsigned JA 7): a column past 7 (a level of 24 or more) or below 0 (-3 or less) ends the call.
#[test]
fn scale_equipped_items_0x006a88f0_a_column_outside_0_to_7_does_nothing() {
    for target in [24, 30, -3, -4, -100] {
        let mut data = columned_tables();
        data.ints.insert((TABLE_AREA_DATA, "targetlevel".into(), 54), target);
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        set_area_id(&mut w, c, 54);
        scale(&mut w, &data, c, 0);
        assert_eq!(
            material_of(&mut w, &data, c, boots),
            BOOTS_MADE_OF,
            "TargetLevel {target}"
        );
        assert!(w.get(c).unwrap().creature.items_scaled);
    }
    for level in [24, 25, 1000, i32::MAX] {
        let data = columned_tables();
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        scale(&mut w, &data, c, level);
        assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF, "level {level}");
    }
}

/// s_equipmentSlots (0xB0F880..0xB0F8B0): slots 0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12 and 13 of the active set are scaled;
/// 3, 8 (the cloak) and 14 on are not, nor an item in the set that is not active.
#[test]
fn scale_equipped_items_0x006a88f0_scales_only_the_listed_slots_of_the_active_set() {
    let data = columned_tables();
    let mut w = World::default();
    let c = creature(&mut w);
    let items: Vec<(i32, u32)> = (0..16)
        .map(|slot| (slot, boots_in_slot(&mut w, &data, c, slot)))
        .collect();
    let other_set = boots_in_slot(&mut w, &data, c, 20);
    let o = w.get_mut(c).unwrap();
    o.equipped.remove(&20);
    o.weapon_sets.insert((1, 0), other_set);
    assert_eq!(active_set(&w, c), 0);
    scale(&mut w, &data, c, 2);
    for (slot, item) in items {
        let want = if [0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 13].contains(&slot) {
            101
        } else {
            BOOTS_MADE_OF
        };
        assert_eq!(material_of(&mut w, &data, c, item), want, "slot {slot}");
    }
    assert_eq!(material_of(&mut w, &data, c, other_set), BOOTS_MADE_OF);
}

/// 0x006A89CC: an empty slot is skipped and the loop goes on; an item only in the last slot (13) is still scaled.
#[test]
fn scale_equipped_items_0x006a88f0_an_empty_slot_is_skipped_not_an_end() {
    let data = columned_tables();
    let mut w = World::default();
    let c = creature(&mut w);
    let last = boots_in_slot(&mut w, &data, c, 13);
    scale(&mut w, &data, c, 2);
    assert_eq!(material_of(&mut w, &data, c, last), 101);
}

/// `CCItem::GetShowMaterial` (0x00752C80, 0x006A89D9): an item whose base item's ShowMaterial is 0 is skipped, the rest
/// still scaled.
#[test]
fn scale_equipped_items_0x006a88f0_an_item_not_showing_its_material_is_skipped() {
    /// Fixture: the scaling boots' base item (light boots, `Tables::new`).
    const BOOTS: i32 = 1;
    let mut data = columned_tables();
    data.ints.insert((BITM_BASE, "showmaterial".into(), BOOTS), 0);
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    scale(&mut w, &data, c, 2);
    assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF);
}

/// 0x006A89E6: an item whose MaterialProgress is 0 is skipped (`JZ 0x006a8a20` before the ts_material read at
/// 0x006A8A0B), whatever ts_material's row 0 holds.
#[test]
fn scale_equipped_items_0x006a88f0_an_item_with_no_progression_is_skipped() {
    let mut data = columned_tables();
    data.ints.insert((TS_MATERIAL, "material1".into(), 0), 82);
    let mut w = World::default();
    let c = creature(&mut w);
    let plain = boots_in_slot(&mut w, &data, c, 4);
    let scaled = boots_in_slot(&mut w, &data, c, 6);
    w.get_mut(plain).unwrap().item.as_mut().unwrap().material_progress = 0;
    scale(&mut w, &data, c, 2);
    assert_eq!(material_of(&mut w, &data, c, plain), BOOTS_MADE_OF);
    assert_eq!(material_of(&mut w, &data, c, scaled), 101);
}

/// 0x006A89EA..0x006A8A1B: a qualifying item takes ts_material's Material<column + 1> in its MaterialProgress row; each
/// item reads its own row.
#[test]
fn scale_equipped_items_0x006a88f0_each_item_takes_its_rows_cell() {
    let mut data = columned_tables();
    data.ints.insert((TS_MATERIAL, "material2".into(), 46), 90);
    let mut w = World::default();
    let c = creature(&mut w);
    let first = boots_in_slot(&mut w, &data, c, 4);
    let second = boots_in_slot(&mut w, &data, c, 6);
    w.get_mut(second).unwrap().item.as_mut().unwrap().material_progress = 46;
    scale(&mut w, &data, c, 3);
    assert_eq!(material_of(&mut w, &data, c, first), 102);
    assert_eq!(material_of(&mut w, &data, c, second), 90);
}

/// 0x006A8A03, 0x006A8A16: a ts_material cell of 0, or one that cannot be read (default 0), leaves the item as it is.
#[test]
fn scale_equipped_items_0x006a88f0_a_0_or_unread_cell_leaves_the_item() {
    let mut data = columned_tables();
    data.ints.insert((TS_MATERIAL, "material1".into(), BOOTS_PROGRESS), 0);
    data.ints.remove(&(TS_MATERIAL, "material4".into(), BOOTS_PROGRESS));
    for level in [2, 10] {
        let mut w = World::default();
        let (c, boots) = scaling_boots_worn(&mut w, &data);
        scale(&mut w, &data, c, level);
        assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF, "level {level}");
    }
}

/// 0x006A8A1B: `SetItemMaterialType` (0x00756540) is called even where the cell is the item's own material: the wearer's
/// appearance slot takes it again, and its stats are taken off and put back on (the armour not counted twice).
#[test]
fn scale_equipped_items_0x006a88f0_sets_the_material_even_where_it_is_the_same() {
    let data = Tables::new();
    // Material2 of row 45 is 60, the boots' own.
    assert_eq!(
        data.m2da_int(TS_MATERIAL, "Material2", BOOTS_PROGRESS, ""),
        Some(BOOTS_MADE_OF)
    );
    let mut w = World::default();
    let (c, boots) = scaling_boots_worn(&mut w, &data);
    let before = armour(&w, c);
    let boots_look = crate::animation::character::slot_of_inventory_slot(6);
    w.get_mut(c)
        .unwrap()
        .creature
        .slot_looks
        .set_slot_material_type(boots_look, 999);
    scale(&mut w, &data, c, 3);
    assert_eq!(material_of(&mut w, &data, c, boots), BOOTS_MADE_OF);
    assert_eq!(
        w.get(c).unwrap().creature.slot_looks.get_slot_material_type(boots_look),
        BOOTS_MADE_OF
    );
    assert!((armour(&w, c) - before).abs() < 1e-6);
}

fn willpower_effects(w: &World, c: u32) -> Vec<(i32, Vec<i32>, Vec<f32>)> {
    w.get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.kind == 1012 && !e.invalid)
        .map(|e| (e.duration_type, e.script.ints.clone(), e.script.floats.clone()))
        .collect()
}

#[test]
fn an_items_properties_come_from_its_template_and_are_applied_while_it_is_worn() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let robe = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("wise_robe.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(robe)] = robe[..] else { panic!("{robe:?}") };
    // Kept as the template lists them: only the second 1002 is dropped; the power-0 1003 stays, as the origins' armour's 10000 does.
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1002), I(0)]),
        [I(2)]
    );
    let Value::Array(_, ids) = call(&mut w, &data, c, GET_ITEM_PROPERTIES, &[O(robe), I(0)]).remove(0) else {
        panic!()
    };
    assert_eq!(ids.to_vec(), [I(1002), I(4001), I(1003)]);
    // In the backpack: nothing on the wearer.
    assert!(willpower_effects(&w, c).is_empty());
    // Worn: the passive row's effect (an EQUIPPED modify property: 2 power of 1 per power on property 3), not
    // the on-hit row's; its id kept on the item.
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(robe), I(255), I(-1)]),
        [I(1)]
    );
    assert_eq!(willpower_effects(&w, c), [(4, vec![3, 0], vec![2.0, 0.0])]);
    let kept = w
        .get(robe)
        .unwrap()
        .item
        .as_ref()
        .unwrap()
        .props
        .property_effects
        .clone();
    assert_eq!(kept.len(), 3);
    assert!(kept[0] > 0 && kept[1] == -1 && kept[2] == -1);
    assert_eq!(w.get(c).unwrap().effects[0].id, kept[0]);
    // Taken off: the effect off, the property still the item's.
    assert_eq!(call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(robe)]), [I(1)]);
    assert!(willpower_effects(&w, c).is_empty());
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1002), I(0)]),
        [I(2)]
    );
    // AddItemProperty on a worn item applies it at once; an existing one keeps its power; RemoveItemProperty
    // takes it off again.
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(robe), I(255), I(-1)]);
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(9)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1002), I(0)]),
        [I(2)]
    );
    call(&mut w, &data, c, REMOVE_ITEM_PROPERTY, &[O(robe), I(1002)]);
    assert!(willpower_effects(&w, c).is_empty());
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1002), I(0)]),
        [I(0)]
    );
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(3)]);
    assert_eq!(willpower_effects(&w, c), [(4, vec![3, 0], vec![3.0, 0.0])]);
    // A power or id not above 0 adds nothing.
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(robe), I(0), I(1)]);
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(robe), I(1003), I(0)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1003), I(0)]),
        [I(0)]
    );
}
/// `CCItem::QueueOnHitEvents` 0x00758180: the item's own on-hit events are posted (0x007581D0 loop) before its runes' (0x0075824B loop).
#[test]
fn queue_on_hit_events_0x00758180_posts_the_items_own_before_its_runes() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, d) = (creature(&mut w), creature(&mut w));
    let make = |w: &mut World, power: i32| {
        let item = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword.uti"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = item[..] else { panic!("{item:?}") };
        call(w, &data, c, ADD_ITEM_PROPERTY, &[O(item), I(4001), I(power)]);
        item
    };
    let sword = make(&mut w, 1);
    let rune = make(&mut w, 2);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().runes = vec![rune];
    w.take_due_events_for_test();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.item_on_hit(c, d, sword);
    let order: Vec<u32> = f.world.take_due_for_test().into_iter().map(|(to, _)| to).collect();
    assert_eq!(order, [sword, rune]);
}

#[test]
fn a_landed_blow_raises_the_on_hit_event_of_the_weapon_and_the_targets_chest() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, d) = (creature(&mut w), creature(&mut w));
    let wear = |w: &mut World, who, resref: &str, slot| {
        let item = call(
            w,
            &data,
            who,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = item[..] else { panic!("{item:?}") };
        call(w, &data, who, EQUIP_ITEM, &[O(who), O(item), I(slot), I(-1)]);
        item
    };
    let sword = wear(&mut w, c, "sword.uti", 0);
    let robe = wear(&mut w, d, "wise_robe.uti", 4);
    // The sword has no on-hit property yet: AddItemProperty(sword, 4001, 3) gives it one (a worn item's passives
    // are not touched).
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(sword), I(4001), I(3)]);
    let hand = |result| crate::game::combat::attack::attack_record::Hand {
        result,
        target: d,
        effect: 1,
    };
    let swing = |hands: [crate::game::combat::attack::attack_record::Hand; 2]| {
        crate::game::combat::attack::attack_record::Swing { hands, left: false }
    };
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    // A miss raises nothing (the inventory events of the setup are drained first).
    f.world.take_due_events_for_test();
    landed_blow(&mut f, c, d, &swing([hand(3), hand(0)]), false);
    assert_eq!(f.world.waiting(), 0);
    // A hit: the sword's 4001 (power 3) for the attacker, the robe's 4001 (power 1) for the struck creature as
    // both attacker and target.
    landed_blow(&mut f, c, d, &swing([hand(1), hand(0)]), false);
    // The event is addressed to the item (0x00758180: receiver and sender the item), its creator the attacker for a
    // weapon and the struck creature for the armour, its target field the struck creature (0x00757FC0).
    let mut events = Vec::new();
    for (to, e) in f.world.take_due_for_test() {
        events.push((to, e.kind, e.creator, e.target, e.objects, e.ints));
    }
    events.sort();
    let mut expected = vec![
        (sword, EVENT_ITEM_ONHIT, c, d, vec![c, sword], vec![4001, 3]),
        (robe, EVENT_ITEM_ONHIT, d, d, vec![d, robe], vec![4001, 1]),
    ];
    expected.sort();
    assert_eq!(events, expected);
    // A swing whose animation name has "|Left" strikes with the off hand's weapon, not the main hand's.
    let dagger = wear(f.world, c, "sword.uti", crate::game::items::SLOT_OFFHAND);
    call(f.world, &data, c, ADD_ITEM_PROPERTY, &[O(dagger), I(4001), I(2)]);
    f.world.take_due_events_for_test();
    let mut left = swing([hand(1), hand(0)]);
    left.left = true;
    landed_blow(&mut f, c, d, &left, false);
    let items: Vec<u32> = f.world.take_due_for_test().into_iter().map(|(to, _)| to).collect();
    assert!(items.contains(&dagger) && !items.contains(&sword), "{items:?}");
}

/// An attacker `c` with a sword in the main hand (on-hit 4001, power 3) and a struck creature `d` in a robe (on-hit 4001,
/// power 1), the setup's events drained: `(w, c, d, sword, robe)`.
fn blow_setup(data: &Tables) -> (World, u32, u32, u32, u32) {
    let mut w = World::default();
    let (c, d) = (creature(&mut w), creature(&mut w));
    let sword = held_item(&mut w, data, c, "sword.uti", crate::game::items::SLOT_MAIN, 3);
    let robe = call(
        &mut w,
        data,
        d,
        CREATE_ITEM_ON_OBJECT,
        &[r("wise_robe.uti"), O(d), I(1), s(""), I(0), I(1)],
    );
    let [O(robe)] = robe[..] else { panic!("{robe:?}") };
    call(&mut w, data, d, EQUIP_ITEM, &[O(d), O(robe), I(4), I(-1)]);
    w.take_due_events_for_test();
    (w, c, d, sword, robe)
}

/// An item of `resref` made on `who`, given the on-hit property 4001 at `power`, put in `slot`.
fn held_item(w: &mut World, data: &Tables, who: u32, resref: &str, slot: i32, power: i32) -> u32 {
    let item = call(
        w,
        data,
        who,
        CREATE_ITEM_ON_OBJECT,
        &[r(resref), O(who), I(1), s(""), I(0), I(1)],
    );
    let [O(item)] = item[..] else { panic!("{item:?}") };
    call(w, data, who, ADD_ITEM_PROPERTY, &[O(item), I(4001), I(power)]);
    w.get_mut(who).unwrap().equipped.insert(slot, item);
    item
}

/// One hand's blow of `result` at `target`, damage effect 7, the main hand's (or the off hand's swing where `left`).
fn one_blow(result: i32, target: u32, left: bool) -> crate::game::combat::attack::attack_record::Swing {
    crate::game::combat::attack::attack_record::Swing {
        hands: [
            crate::game::combat::attack::attack_record::Hand {
                result,
                target,
                effect: 7,
            },
            crate::game::combat::attack::attack_record::Hand::default(),
        ],
        left,
    }
}

/// The blow struck as `CCCreature::RaiseAttackImpact` raises it ([`crate::game::swing::strike`]), and what it queued: the object
/// each event is for and the event.
fn struck(
    w: &mut World,
    data: &Tables,
    c: u32,
    d: u32,
    blow: &crate::game::combat::attack::attack_record::Swing,
) -> Vec<(u32, crate::scripting::events::EventData)> {
    let mut f = Functions::new(w);
    f.data = Some(data);
    // A swing's blow: its ATTACK_IMPACT and its weapons' on-hit events (`RaiseAttackImpact` 0x006A6080).
    crate::game::combat::attack::swing::attack_impact(f.world, c, d, blow);
    crate::game::items::item_props::landed_blow(&mut f, c, d, blow, false);
    f.world.take_due_for_test()
}

/// `RaiseAttackImpact` 0x006A6080: a record of result 0 raises nothing (0x006A60C3 `JZ` to the end), no ATTACK_IMPACT and
/// no on-hit events.
#[test]
fn raise_attack_impact_0x006a6080_a_hand_without_a_result_raises_nothing() {
    let data = Tables::new();
    let (mut w, c, d, _, _) = blow_setup(&data);
    assert!(struck(&mut w, &data, c, d, &one_blow(0, d, false)).is_empty());
}

/// 0x006A6101..0x006A615F: ATTACK_IMPACT (29) to the attacker, due now: creator the attacker, target field the record's
/// target, objects the attacker and the target, ints the result and the damage effect's id.
#[test]
fn raise_attack_impact_0x006a6080_queues_attack_impact_to_the_attacker() {
    let data = Tables::new();
    let (mut w, c, d, _, _) = blow_setup(&data);
    w.now = 2.0;
    let events = struck(&mut w, &data, c, d, &one_blow(1, d, false));
    let impacts: Vec<_> = events
        .iter()
        .filter(|(_, e)| e.kind == crate::game::combat::attack::ATTACK_IMPACT)
        .collect();
    assert_eq!(impacts.len(), 1, "{events:?}");
    let (to, e) = impacts[0];
    assert_eq!(*to, c);
    assert_eq!((e.creator, e.target), (c, d));
    assert_eq!(e.objects, [c, d]);
    assert_eq!(e.ints, [1, 7]);
}

/// A miss (`RESULT_MISS`) raises its ATTACK_IMPACT and no on-hit events (0x006A6171 `JZ` past them).
#[test]
fn raise_attack_impact_0x006a6080_a_miss_raises_the_impact_but_no_on_hit_events() {
    let data = Tables::new();
    let (mut w, c, d, _, _) = blow_setup(&data);
    let events = struck(
        &mut w,
        &data,
        c,
        d,
        &one_blow(crate::game::combat::attack::RESULT_MISS, d, false),
    );
    let kinds: Vec<i32> = events.iter().map(|(_, e)| e.kind).collect();
    assert_eq!(kinds, [crate::game::combat::attack::ATTACK_IMPACT]);
}

/// The bite slot's item (`SLOT_BITE`, 0x006A6188) is the blow's weapon when there is one, the attacker its creator; the
/// main hand's sword is then not used (0x006A6196 `JNZ`), even on a left swing.
#[test]
fn raise_attack_impact_0x006a6080_the_bite_slots_item_is_the_weapon_first() {
    let data = Tables::new();
    let (mut w, c, d, sword, _) = blow_setup(&data);
    let bite = held_item(&mut w, &data, c, "sword.uti", crate::game::items::SLOT_BITE, 2);
    w.take_due_events_for_test();
    for left in [false, true] {
        let events = struck(&mut w, &data, c, d, &one_blow(1, d, left));
        let on_hit: Vec<_> = events
            .iter()
            .filter(|(to, e)| e.kind == EVENT_ITEM_ONHIT && *to != d && e.creator == c)
            .map(|(to, _)| *to)
            .collect();
        assert_eq!(on_hit, [bite], "left {left}: {events:?}");
        assert!(!events.iter().any(|(to, _)| *to == sword));
    }
}

/// Without a bite item the weapon is the main hand's (slot 0), or the off hand's (slot 1) on a left swing
/// (`SwingIsMainHand` false, 0x006A61A1..0x006A61BE); nothing in that slot raises no weapon events (0x006A61C7 `JZ`).
#[test]
fn raise_attack_impact_0x006a6080_the_hands_weapon_by_the_swings_side() {
    let data = Tables::new();
    let (mut w, c, d, sword, robe) = blow_setup(&data);
    let weapons = |events: &[(u32, crate::scripting::events::EventData)]| -> Vec<u32> {
        events
            .iter()
            .filter(|(to, e)| e.kind == EVENT_ITEM_ONHIT && *to != robe)
            .map(|(to, _)| *to)
            .collect()
    };
    let main = struck(&mut w, &data, c, d, &one_blow(1, d, false));
    assert_eq!(weapons(&main), [sword]);
    // A left swing with nothing in the off hand: no weapon events, the chest's still.
    let bare = struck(&mut w, &data, c, d, &one_blow(1, d, true));
    assert!(weapons(&bare).is_empty(), "{bare:?}");
    assert!(bare.iter().any(|(to, _)| *to == robe));
    let dagger = held_item(&mut w, &data, c, "sword.uti", crate::game::items::SLOT_OFFHAND, 2);
    w.take_due_events_for_test();
    let off = struck(&mut w, &data, c, d, &one_blow(1, d, true));
    assert_eq!(weapons(&off), [dagger]);
}

/// The struck creature's chest item (slot 4, 0x006A61F7) raises its on-hit events with the struck creature as creator
/// (0x006A620C); a creature wearing none raises none.
#[test]
fn raise_attack_impact_0x006a6080_the_struck_creatures_chest_raises_its_own() {
    let data = Tables::new();
    let (mut w, c, d, _, robe) = blow_setup(&data);
    let events = struck(&mut w, &data, c, d, &one_blow(1, d, false));
    let chest: Vec<_> = events.iter().filter(|(to, _)| *to == robe).collect();
    assert_eq!(chest.len(), 1, "{events:?}");
    let (_, e) = chest[0];
    assert_eq!((e.kind, e.creator, e.target), (EVENT_ITEM_ONHIT, d, d));
    assert_eq!(e.objects, [d, robe]);
    w.get_mut(d).unwrap().equipped.remove(&SLOT_CHEST);
    let bare = struck(&mut w, &data, c, d, &one_blow(1, d, false));
    assert!(!bare.iter().any(|(to, _)| *to == robe), "{bare:?}");
}

/// The order of one blow's events: ATTACK_IMPACT first (0x006A615F), then the weapon's on-hit events (0x006A61D4), then the
/// chest item's (0x006A620C).
#[test]
fn raise_attack_impact_0x006a6080_queues_the_impact_then_the_weapon_then_the_chest() {
    let data = Tables::new();
    let (mut w, c, d, sword, robe) = blow_setup(&data);
    let order: Vec<u32> = struck(&mut w, &data, c, d, &one_blow(1, d, false))
        .into_iter()
        .map(|(to, _)| to)
        .collect();
    assert_eq!(order, [c, sword, robe]);
}

/// A shot's on-hit events are the ammunition's in RANGEDAMMO (`OnAnimEventProjectileLoad` 0x006B7259..0x006B7280, the
/// shooter their creator), never the struck creature's chest, and none for a result of 0, 3 or 5 (0x007E8942).
#[test]
fn a_landed_shot_raises_the_on_hit_events_of_the_ammunition_only() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, d) = (creature(&mut w), creature(&mut w));
    let made = |w: &mut World, who, resref: &str| {
        let item = call(
            w,
            &data,
            who,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = item[..] else { panic!("{item:?}") };
        item
    };
    let ammo = made(&mut w, c, "sword.uti");
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(ammo), I(4001), I(3)]);
    w.get_mut(c).unwrap().equipped.insert(SLOT_RANGEDAMMO, ammo);
    let robe = made(&mut w, d, "wise_robe.uti");
    call(&mut w, &data, d, EQUIP_ITEM, &[O(d), O(robe), I(4), I(-1)]);
    let shot = |result| crate::game::combat::attack::attack_record::Swing {
        hands: [
            crate::game::combat::attack::attack_record::Hand {
                result,
                target: d,
                effect: 1,
            },
            crate::game::combat::attack::attack_record::Hand::default(),
        ],
        left: false,
    };
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    for result in [0, 3, 5] {
        f.world.take_due_events_for_test();
        landed_blow(&mut f, c, d, &shot(result), true);
        assert_eq!(f.world.waiting(), 0, "result {result} raises nothing");
    }
    f.world.take_due_events_for_test();
    landed_blow(&mut f, c, d, &shot(1), true);
    let events: Vec<_> = f
        .world
        .take_due_for_test()
        .into_iter()
        .map(|(to, e)| (to, e.kind, e.creator, e.target, e.objects, e.ints))
        .collect();
    assert_eq!(events, [(ammo, EVENT_ITEM_ONHIT, c, d, vec![c, ammo], vec![4001, 3])]);
    // With no ammunition, nothing.
    f.world.get_mut(c).unwrap().equipped.remove(&SLOT_RANGEDAMMO);
    landed_blow(&mut f, c, d, &shot(1), true);
    assert_eq!(f.world.waiting(), 0);
}

/// `CCItem::GetPiercingType` (0x007532A0, the GetInt at 0x007532C5): bitm_base's PiercingType of the item's base item.
#[test]
fn get_piercing_type_0x007532a0_is_the_base_items_cell() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "piercingtype".into(), 2), 1);
    data.ints.insert((BITM_BASE, "piercingtype".into(), 5), 2);
    let mut w = World::default();
    let sword = made(&mut w, 2);
    let maul = made(&mut w, 5);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.get_piercing_type(sword), 1);
    assert_eq!(f.get_piercing_type(maul), 2);
}

/// A base item whose row has no PiercingType answers 0: the local is 0 (0x007532AB) and GetInt writes only a cell it finds.
#[test]
fn get_piercing_type_0x007532a0_of_a_missing_cell_is_zero() {
    let data = Tables::new();
    let mut w = World::default();
    let shield = made(&mut w, 6);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.get_piercing_type(shield), 0);
}

/// With no rules object (0x007532A9-0x007532AE) the answer is 0, whatever the item.
#[test]
fn get_piercing_type_0x007532a0_with_no_rules_is_zero() {
    let mut w = World::default();
    let sword = made(&mut w, 2);
    let f = Functions::new(&mut w);
    assert!(f.data.is_none());
    assert_eq!(f.get_piercing_type(sword), 0);
}

/// A creature, its script set (so an EQUIP or UNEQUIP it is sent is tried and, with no scripts here, logged:
/// `event <kind> of <id>`), and a maker of items by base item.
fn rigged(data: &Tables) -> (World, u32) {
    let _ = data;
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().script = "creature_core".into();
    (w, c)
}

/// `CanEquipItemInSlot` (0x006AF630): reason 0 for the slot 255, one outside the item's mask, one holding an
/// irremovable item; 2 for a heavy one-hander in the off hand of a pool member without the ability 3036; else 1.
#[test]
fn a_slot_takes_an_item_by_the_reasons_of_can_equip_item_in_slot() {
    use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
    let mut data = Tables::new();
    // Base item 200 fits the main hand and the off hand, and is heavy.
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 3);
    data.ints.insert((BITM_BASE, "isheavy".into(), 200), 1);
    let (mut w, c) = rigged(&data);
    let heavy = made(&mut w, 200);
    let other = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, SLOT_INVALID), EQUIP_NO);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, 4,), EQUIP_NO);
    // A slot's bit is `1 << (slot & 31)` (0x006AF660): 32 is slot 0's; and a base item with no column takes no slot (0x006AF664).
    assert_eq!(f.can_equip_item_in_slot(c, heavy, 32), EQUIP_OK);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, 36), EQUIP_NO);
    let columnless = made(f.world, 3);
    assert_eq!(f.can_equip_item_in_slot(c, columnless, SLOT_MAIN), EQUIP_NO);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, SLOT_MAIN,), EQUIP_OK);
    assert_eq!(
        f.can_equip_item_in_slot(c, heavy, SLOT_OFFHAND),
        EQUIP_OK,
        "not in the pool"
    );
    crate::game::party::membership::set_follower_state(f.world, c, 1);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, SLOT_OFFHAND,), EQUIP_UNUSABLE);
    assert_eq!(f.can_equip_item_in_slot(c, heavy, SLOT_MAIN,), EQUIP_OK);
    // Whatever is in the slot must be removable.
    assert!(f.equip(c, other, SLOT_MAIN, -1));
    f.item_mut(other).unwrap().irremovable = true;
    assert_eq!(f.can_equip_item_in_slot(c, heavy, SLOT_MAIN,), EQUIP_NO);
}

/// Fixture: a base item for the main hand and the off hand (EquippableSlots 3), heavy.
const HEAVY_BASE: i32 = 200;
/// Fixture: a base item for the main hand and the off hand, not heavy.
const LIGHT_BASE: i32 = 201;
/// Fixture: a base item for the main hand alone (EquippableSlots 1): two-handed.
const TWO_HANDED_BASE: i32 = 202;

/// Tables for `CanEquipItemInSlot` (0x006AF630): the three base items above, and ability 3036 as a talent where
/// `talent_type` names its abi_base `AbilityType`.
fn slot_tables(talent_type: Option<i32>) -> Tables {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "equippableslots".into(), HEAVY_BASE), 3);
    data.ints.insert((BITM_BASE, "isheavy".into(), HEAVY_BASE), 1);
    data.ints.insert((BITM_BASE, "equippableslots".into(), LIGHT_BASE), 3);
    data.ints
        .insert((BITM_BASE, "equippableslots".into(), TWO_HANDED_BASE), 1);
    if let Some(kind) = talent_type {
        data.ints.insert(
            (
                crate::TABLE_ABILITIES,
                "abilitytype".into(),
                crate::game::items::equipment::HEAVY_OFF_HAND_ABILITY,
            ),
            kind,
        );
    }
    data
}

/// `CanEquipItemInSlot`'s reason for an item in a slot.
fn slot_reason(w: &mut World, data: &Tables, c: u32, item: u32, slot: i32) -> u8 {
    let mut f = Functions::new(w);
    f.data = Some(data);
    f.can_equip_item_in_slot(c, item, slot)
}

/// An irremovable item (byte +0x630) put in a slot of the creature's active set.
fn irremovable_in(w: &mut World, c: u32, slot: i32) -> u32 {
    let i = made(w, LIGHT_BASE);
    w.get_mut(i).unwrap().item.as_mut().unwrap().irremovable = true;
    w.get_mut(c).unwrap().equipped.insert(slot, i);
    i
}

fn mark_damaged(w: &mut World, item: u32) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().damaged = true;
}

/// 0x006AF695 / 0x006AF6CA: an irremovable item in the asked slot answers 0, before the use test, so an item the creature
/// cannot use is 0 there and not 2; an emptied slot takes the item.
#[test]
fn can_equip_item_in_slot_0x006af630_an_irremovable_occupant_refuses_before_the_use_test() {
    use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_OK);
    let held = irremovable_in(&mut w, c, SLOT_MAIN);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_NO);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_OFFHAND), EQUIP_OK);
    mark_damaged(&mut w, light);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_NO);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_OFFHAND), EQUIP_UNUSABLE);
    w.get_mut(held).unwrap().item.as_mut().unwrap().irremovable = false;
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_UNUSABLE);
}

/// 0x006AF6C6: a two-handed item (EquippableSlots 1) asked for the main hand answers 0 where the off hand's item is
/// irremovable; a removable one there is no bar, and a one-hander is not asked about the off hand at all.
#[test]
fn can_equip_item_in_slot_0x006af630_a_two_hander_is_barred_by_an_irremovable_off_hand() {
    use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK};
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let great = made(&mut w, TWO_HANDED_BASE);
    let light = made(&mut w, LIGHT_BASE);
    let off = irremovable_in(&mut w, c, SLOT_OFFHAND);
    assert_eq!(slot_reason(&mut w, &data, c, great, SLOT_MAIN), EQUIP_NO);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_OK);
    w.get_mut(off).unwrap().item.as_mut().unwrap().irremovable = false;
    assert_eq!(slot_reason(&mut w, &data, c, great, SLOT_MAIN), EQUIP_OK);
}

/// 0x006AF6DA: an item the creature cannot use (`CanUseItem` 0x006AE8B0; a damaged one) answers 2 for each slot its mask
/// has, but 0 for a slot outside the mask (the mask is asked first, 0x006AF664).
#[test]
fn can_equip_item_in_slot_0x006af630_an_unusable_item_is_2_in_any_slot_it_fits() {
    use crate::game::items::equipment::{EQUIP_NO, EQUIP_UNUSABLE};
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    mark_damaged(&mut w, light);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_UNUSABLE);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_OFFHAND), EQUIP_UNUSABLE);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_RANGEDAMMO), EQUIP_NO);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_INVALID), EQUIP_NO);
}

/// 0x006AF6F1 to 0x006AF740: a heavy one-hander in the off hand of a party-pool member without the talent 3036 is 2;
/// outside the pool it is 1, and the main hand takes it either way. A light one-hander is never asked.
#[test]
fn can_equip_item_in_slot_0x006af630_a_heavy_off_hand_needs_the_pool_and_no_talent_to_refuse() {
    use crate::game::items::equipment::{EQUIP_OK, EQUIP_UNUSABLE};
    let data = slot_tables(Some(crate::game::abilities::held::TALENT));
    let (mut w, c) = rigged(&data);
    let heavy = made(&mut w, HEAVY_BASE);
    let light = made(&mut w, LIGHT_BASE);
    assert_eq!(
        slot_reason(&mut w, &data, c, heavy, SLOT_OFFHAND),
        EQUIP_OK,
        "not in the pool"
    );
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    assert_eq!(slot_reason(&mut w, &data, c, heavy, SLOT_OFFHAND), EQUIP_UNUSABLE);
    assert_eq!(slot_reason(&mut w, &data, c, heavy, SLOT_MAIN), EQUIP_OK);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_OFFHAND), EQUIP_OK);
}

/// 0x006AF73E: a pool member with ability 3036 among its talents takes a heavy one-hander in the off hand.
#[test]
fn can_equip_item_in_slot_0x006af630_the_talent_lets_a_pool_member_hold_a_heavy_off_hand() {
    use crate::game::items::equipment::{EQUIP_OK, HEAVY_OFF_HAND_ABILITY};
    let data = slot_tables(Some(crate::game::abilities::held::TALENT));
    let (mut w, c) = rigged(&data);
    let heavy = made(&mut w, HEAVY_BASE);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    w.get_mut(c).unwrap().abilities.give(
        crate::game::abilities::held::AbilityType::Talent,
        HEAVY_OFF_HAND_ABILITY,
    );
    assert_eq!(slot_reason(&mut w, &data, c, heavy, SLOT_OFFHAND), EQUIP_OK);
}

/// `HasAbility(3036, 1)` (0x006AF72C): the type given is taken as is (0x00719990), so only the talents' vector is
/// searched (0x007199D0). Ability 3036 held but kept as an item ability, or with no abi_base row (in no vector), does
/// not let a pool member hold a heavy one-hander in the off hand.
#[test]
fn can_equip_item_in_slot_0x006af630_only_the_talent_vector_is_searched_for_3036() {
    use crate::game::abilities::held::ITEM;
    use crate::game::items::equipment::{EQUIP_UNUSABLE, HEAVY_OFF_HAND_ABILITY};
    for kind in [Some(ITEM), None] {
        let data = slot_tables(kind);
        let (mut w, c) = rigged(&data);
        let heavy = made(&mut w, HEAVY_BASE);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.get_mut(c)
            .unwrap()
            .abilities
            .give_by_table(&data, HEAVY_OFF_HAND_ABILITY);
        assert_eq!(
            slot_reason(&mut w, &data, c, heavy, SLOT_OFFHAND),
            EQUIP_UNUSABLE,
            "AbilityType {kind:?}"
        );
    }
}

/// Tables for `CItem::IsHeavyOneHanded` (0x00A664E0): `slot_tables`' base items, with 210 both hands and IsHeavy 0, 211
/// both hands and no IsHeavy cell, 212 both hands and RANGEDAMMO (7) and heavy, 213 heavy with no EquippableSlots cell.
fn heavy_tables() -> Tables {
    let mut data = slot_tables(None);
    for (base, slots, heavy) in [
        (210, Some(3), Some(0)),
        (211, Some(3), None),
        (212, Some(7), Some(1)),
        (213, None, Some(1)),
    ] {
        if let Some(s) = slots {
            data.ints.insert((BITM_BASE, "equippableslots".into(), base), s);
        }
        if let Some(h) = heavy {
            data.ints.insert((BITM_BASE, "isheavy".into(), base), h);
        }
    }
    data
}

/// A party-pool member without ability 3036, the one creature `CanEquipItemInSlot` (0x006AF630) asks about heavy
/// one-handers for.
fn pool_member(data: &Tables) -> (World, u32) {
    let (mut w, c) = rigged(data);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    (w, c)
}

/// `CItem::IsHeavyOneHanded` (0x00A664E0): EquippableSlots exactly `SlotToMask(1) | SlotToMask(0)` and IsHeavy non-zero
/// (0x00A66534) is heavy one-handed, so a pool member without the talent cannot hold it in the off hand; the main hand
/// takes it.
#[test]
fn is_heavy_one_handed_0x00a664e0_both_hands_and_heavy_is_heavy() {
    use crate::game::items::equipment::{EQUIP_OK, EQUIP_UNUSABLE};
    let data = heavy_tables();
    let (mut w, c) = pool_member(&data);
    let heavy = made(&mut w, HEAVY_BASE);
    assert_eq!(slot_reason(&mut w, &data, c, heavy, SLOT_OFFHAND), EQUIP_UNUSABLE);
    assert_eq!(slot_reason(&mut w, &data, c, heavy, SLOT_MAIN), EQUIP_OK);
}

/// `CItem::IsHeavyOneHanded` (0x00A664E0): IsHeavy read as 0, or not there at all (the read into 0 fails, `JZ` at
/// 0x00A6652C), is not heavy: the pool member's off hand takes the item.
#[test]
fn is_heavy_one_handed_0x00a664e0_isheavy_0_or_missing_is_not_heavy() {
    use crate::game::items::equipment::EQUIP_OK;
    let data = heavy_tables();
    let (mut w, c) = pool_member(&data);
    let zero = made(&mut w, 210);
    let missing = made(&mut w, 211);
    assert_eq!(slot_reason(&mut w, &data, c, zero, SLOT_OFFHAND), EQUIP_OK);
    assert_eq!(slot_reason(&mut w, &data, c, missing, SLOT_OFFHAND), EQUIP_OK);
}

/// `CItem::IsHeavyOneHanded` (0x00A664E0): the mask must be exactly the two hands (`CMP EAX, EDI; JNZ` at 0x00A66503): a
/// heavy item that also fits RANGEDAMMO (7) is not heavy one-handed, and the pool member's off hand takes it.
#[test]
fn is_heavy_one_handed_0x00a664e0_another_mask_is_not_heavy_one_handed() {
    use crate::game::items::equipment::EQUIP_OK;
    let data = heavy_tables();
    let (mut w, c) = pool_member(&data);
    let wide = made(&mut w, 212);
    assert_eq!(slot_reason(&mut w, &data, c, wide, SLOT_OFFHAND), EQUIP_OK);
}

/// `CItem::IsHeavyOneHanded` (0x00A664E0): a heavy item with no EquippableSlots cell is not heavy one-handed
/// (`GetEquippableSlots` 0x00A66440 gives no 3). `CanEquipItemInSlot` has already refused it for the off hand by its mask
/// (reason 0, 0x006AF664), never reaching the heavy test's reason 2.
#[test]
fn is_heavy_one_handed_0x00a664e0_no_equippable_slots_is_not_heavy_one_handed() {
    use crate::game::items::equipment::EQUIP_NO;
    let data = heavy_tables();
    let (mut w, c) = pool_member(&data);
    let bare = made(&mut w, 213);
    assert_eq!(slot_reason(&mut w, &data, c, bare, SLOT_OFFHAND), EQUIP_NO);
}

/// 0x006AF75E: the answer is true only for reason 1. An equip (`CanAdd` 0x007970D0) goes through on reason 1 and is
/// refused on reason 2 and on reason 0, the slot left as it was.
#[test]
fn can_equip_item_in_slot_0x006af630_only_reason_1_lets_an_equip_through() {
    use crate::game::items::equipment::{EQUIP_NO, EQUIP_OK, EQUIP_UNUSABLE};
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    let broken = made(&mut w, LIGHT_BASE);
    mark_damaged(&mut w, broken);
    let great = made(&mut w, TWO_HANDED_BASE);
    assert_eq!(slot_reason(&mut w, &data, c, broken, SLOT_OFFHAND), EQUIP_UNUSABLE);
    assert_eq!(slot_reason(&mut w, &data, c, great, SLOT_OFFHAND), EQUIP_NO);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_OFFHAND), EQUIP_OK);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!f.equip(c, broken, SLOT_OFFHAND, -1));
    assert!(!f.equip(c, great, SLOT_OFFHAND, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), None);
    assert!(f.equip(c, light, SLOT_OFFHAND, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), Some(&light));
}

#[test]
fn an_equip_asks_the_slot_unless_the_wrappers_are_bypassed() {
    // Equipment::CanAdd 0x007970D0 asks CanEquipItemInSlot 0x006AF630 before the move; flag 0x100 skips it.
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 3);
    data.ints.insert((BITM_BASE, "isheavy".into(), 200), 1);
    let (mut w, c) = rigged(&data);
    let heavy = made(&mut w, 200);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    crate::game::party::membership::set_follower_state(f.world, c, 1);
    assert!(
        !f.equip(c, heavy, SLOT_OFFHAND, -1),
        "refused: the pool member lacks the ability"
    );
    assert!(f.with_flags(NO_WRAPPER_CHECK, |f| f.equip(c, heavy, SLOT_OFFHAND, -1)));
}

/// `Equipment::CanAdd` (0x007970D0): `CanEquipItemInSlot` answering `EQUIP_OK` for the record's slot (`[record+8]`,
/// 0x007970DB) lets the equip through, the item in that slot.
#[test]
fn equipment_can_add_0x007970d0_an_ok_slot_takes_the_item() {
    use crate::game::items::equipment::EQUIP_OK;
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_OK);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, light, SLOT_MAIN, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&light));
}

/// `Equipment::CanAdd` (0x007970D0): `EQUIP_UNUSABLE` (an item the creature cannot use) is not `EQUIP_OK`, so the equip
/// is refused and the slot keeps what it held.
#[test]
fn equipment_can_add_0x007970d0_an_unusable_item_is_refused() {
    use crate::game::items::equipment::EQUIP_UNUSABLE;
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let held = made(&mut w, LIGHT_BASE);
    let broken = made(&mut w, LIGHT_BASE);
    mark_damaged(&mut w, broken);
    assert_eq!(slot_reason(&mut w, &data, c, broken, SLOT_MAIN), EQUIP_UNUSABLE);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, held, SLOT_MAIN, -1));
    assert!(!f.equip(c, broken, SLOT_MAIN, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&held));
}

/// `Equipment::CanAdd` (0x007970D0): `EQUIP_NO` (the slot holds an irremovable item) refuses the equip, and the
/// irremovable item stays in the slot.
#[test]
fn equipment_can_add_0x007970d0_a_slot_answering_no_refuses_the_item() {
    use crate::game::items::equipment::EQUIP_NO;
    let data = slot_tables(None);
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    let stuck = irremovable_in(&mut w, c, SLOT_MAIN);
    assert_eq!(slot_reason(&mut w, &data, c, light, SLOT_MAIN), EQUIP_NO);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!f.equip(c, light, SLOT_MAIN, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&stuck));
}

fn made(w: &mut World, base: i32) -> u32 {
    let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    // No ability, as a template without one has (AbilityID -1).
    let t = ItemTemplate {
        base_item: base,
        stack: 1,
        ability: -1,
        ..ItemTemplate::default()
    };
    let mut data = ItemData::of(&t);
    // No ability (200000, the shipped items' none): an item ability would queue its own ABILITY_ACQUIRED events.
    data.ability = 200_000;
    w.get_mut(id).unwrap().item = Some(data);
    id
}

/// How many events of `kind` have been delivered at once to `c` since the deliveries were last taken.
fn sent(w: &World, kind: i32, c: u32) -> usize {
    w.raised_now
        .iter()
        .filter(|(to, q)| *to == c && q.event.kind == kind)
        .count()
}

/// The inventory's drop (`HandleMessage_DropItemMessage` 0x006A72E0) removes the item with the global flag 0x400 set: its
/// INVENTORY_REMOVED reaches the holder at once, not on a later pass of the events.
#[test]
fn a_dropped_items_removal_is_told_to_its_holder_at_once() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let hero = w.hero();
    let (kept_waiting, dropped) = (made(&mut w, 2), made(&mut w, 2));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.add_item(kept_waiting, hero) && f.add_item(dropped, hero));
    f.world.take_due_events_for_test();
    // A plain removal queues its INVENTORY_REMOVED for a later pass...
    f.remove_and_destroy(kept_waiting);
    let queued = f.world.waiting();
    assert!(queued >= 1);
    // ...the drop's, under the flag 0x400, is delivered at once and queues none.
    destroy_item(&mut f, dropped);
    assert_eq!(f.world.waiting(), queued);
    assert!(f.world.get(dropped).is_none());
}

#[test]
fn two_handed_is_equippable_slots_exactly_one() {
    // 0x00A664C0: EquippableSlots == 1, no Type test.
    let mut data = Tables::new();
    for (base, slots, kind) in [(22, 3, 5), (23, 1, 3), (24, 8192, 2)] {
        data.ints.insert((BITM_BASE, "equippableslots".into(), base), slots);
        data.ints.insert((BITM_BASE, "type".into(), base), kind);
    }
    let (mut w, _) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    // A greatsword (1, melee), a shortbow (1, ranged), a shield whose slots word is 1 (no Type test): two-handed.
    // A longsword (3), a staff with slots 3 and a word of 8192: not, whatever the Type.
    for (base, two) in [(5, true), (19, true), (23, true), (2, false), (22, false), (24, false)] {
        let item = f.world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        f.world.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..ItemTemplate::default()
        }));
        assert_eq!(f.two_handed(item), two, "base {base}");
    }
}

#[test]
fn an_equip_into_another_set_has_no_stats_and_no_event_and_minus_one_is_the_active_set() {
    // Equipment's add callback (0x00797D10) acts for the active set only; set -1 is the active one (0x00797AA0).
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    let other = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, 1));
    assert_eq!(sent(f.world, 11, c), 0);
    assert!(f.world.get(c).unwrap().equipped.is_empty());
    assert_eq!(f.world.get(c).unwrap().weapon_sets.get(&(1, SLOT_MAIN)), Some(&sword));
    assert!(f.item(sword).unwrap().applied.is_empty());
    // Taken out again: no UNEQUIP either.
    f.take_item(sword);
    assert_eq!(sent(f.world, 12, c), 0);
    // -1: the active set, EQUIP at once.
    assert!(f.equip(c, other, SLOT_MAIN, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&other));
    assert_eq!(sent(f.world, 11, c), 1);
}

/// `Equipment::AddAt` (0x00797AA0): a set number not below the set count is replaced by the active set (0x00797AB9..0x00797AC3),
/// whichever set is active, so the item goes to the live slot with its EQUIP.
#[test]
fn add_at_0x00797aa0_a_set_not_below_the_count_is_the_active_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (first, second) = (made(&mut w, LONGSWORD), made(&mut w, LONGSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, first, SLOT_MAIN, 7));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&first));
    assert!(f.world.get(c).unwrap().weapon_sets.is_empty());
    assert_eq!(sent(f.world, 11, c), 1);
    // With set 1 active, 2 (the count) is set 1's live slots too.
    f.take_item(first);
    f.switch_weapon_set(c, 1);
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, second, SLOT_MAIN, 2));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&second));
    assert!(f.world.get(c).unwrap().weapon_sets.is_empty());
    assert_eq!(sent(f.world, 11, c), 1);
}

/// `Equipment::AddAt` (0x00797AA0): the active set's own number sends the add to the live slots (+0x24, 0x00797AE4 not
/// taken), as -1 does: with set 1 active, an item asked into set 1 is worn at once.
#[test]
fn add_at_0x00797aa0_the_active_sets_number_goes_to_the_live_slots() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, 1);
    assert!(f.equip(c, sword, SLOT_MAIN, 1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
    assert!(f.world.get(c).unwrap().weapon_sets.is_empty());
    assert_eq!(sent(f.world, 11, c), 1);
}

/// `Equipment::AddAt` (0x00797AA0): a set below the count that is not the active one sends the add to that set's own
/// storage (0x00797B20..0x00797B63): with set 1 active, an item asked into set 0 waits there, not worn, with no EQUIP.
#[test]
fn add_at_0x00797aa0_another_set_keeps_the_item_in_its_own_storage() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, 1);
    assert!(f.equip(c, sword, SLOT_MAIN, 0));
    let o = f.world.get(c).unwrap();
    assert!(o.equipped.is_empty());
    assert_eq!(o.weapon_sets.get(&(0, SLOT_MAIN)), Some(&sword));
    assert_eq!(sent(f.world, 11, c), 0);
    assert!(f.item(sword).unwrap().applied.is_empty());
}

/// `Equipment::AddAt` (0x00797AA0): the record's slot (+0x8, 0x00797ACD) is handed on unchanged to whichever storage the
/// set chooses: an off hand item is the off hand's in the live slots and in a stowed set alike.
#[test]
fn add_at_0x00797aa0_the_slot_asked_is_the_slot_of_either_storage() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (live, stowed) = (made(&mut w, LONGSWORD), made(&mut w, LONGSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, live, SLOT_OFFHAND, -1));
    assert!(f.equip(c, stowed, SLOT_OFFHAND, 1));
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_OFFHAND), Some(&live));
    assert_eq!(o.equipped.len(), 1);
    assert_eq!(o.weapon_sets.get(&(1, SLOT_OFFHAND)), Some(&stowed));
    assert_eq!(o.weapon_sets.len(), 1);
}

/// `Equipment::AddAt` (0x00797AA0) sends a slot outside the three weapon slots, asked into a set not active, to that set's
/// storage all the same (0x00797B20), and an `EquipmentSet` has slots 0, 1 and 2 alone (0x0080D390): its lookup finds no
/// occupant (0x007F5170) and its placement writes nothing (0x007F5200). The boots worn stay worn, the new pair is in no
/// slot and no backpack, no EQUIP runs, and the move answers done.
#[test]
fn add_at_0x00797aa0_a_stowed_set_has_no_slot_for_armour_so_the_item_ends_in_no_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (worn, new) = (made(&mut w, LIGHT_BOOTS), made(&mut w, LIGHT_BOOTS));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, worn, 6, -1));
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, new, 6, 1));
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&6), Some(&worn), "nothing is put out of the live slot");
    assert!(o.equipped.values().all(|&i| i != new));
    assert!(o.weapon_sets.is_empty());
    assert!(!f.world.backpack(c).contains(&new) && !f.world.backpack(c).contains(&worn));
    assert_eq!(sent(f.world, 11, c), 0);
    assert_eq!(sent(f.world, 12, c), 0);
    assert!(f.item(new).unwrap().applied.is_empty());
}

/// The move into a stowed set's armour slot is never one already there (`Equipment::SameKey` 0x007973A0: the sets differ),
/// so the boots worn, asked into set 1, are taken out of the live slot (UNEQUIP) and `Equipment::AddAt` (0x00797AA0) hands
/// them to the set's storage, which has no such slot: they end in no slot.
#[test]
fn add_at_0x00797aa0_worn_armour_asked_into_a_stowed_set_leaves_its_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let boots = made(&mut w, LIGHT_BOOTS);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, boots, 6, -1));
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, boots, 6, 1));
    let o = f.world.get(c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
    assert_eq!(sent(f.world, 12, c), 1);
    assert_eq!(sent(f.world, 11, c), 0);
}

#[test]
fn a_stow_raises_removed_and_added_and_unequips_the_active_sets_items_only() {
    // StoreFollowerInventory (0x00638EB0) sets flag 0x100 alone: REMOVED and ADDED are raised per item
    // (silenced by 0x2 alone); UNEQUIP only for the active set (the remove callback, 0x00797E20).
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let active = made(&mut w, 2);
    let waiting = made(&mut w, 6);
    let carried = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, active, SLOT_MAIN, -1));
    assert!(f.equip(c, waiting, SLOT_OFFHAND, 1));
    f.put_in(c, carried);
    f.log.clear();
    f.world.take_raised_now();
    let before = f.log.len();
    assert_eq!(before, 0);
    let stow = |f: &mut Functions<'_>, item| f.with_flags(NO_WRAPPER_CHECK, |f| f.move_into(item, chest));
    stow(&mut f, active);
    assert_eq!(sent(f.world, 12, c), 1);
    stow(&mut f, waiting);
    stow(&mut f, carried);
    assert_eq!(sent(f.world, 12, c), 1);
    let mut kinds = Vec::new();
    while let Some((to, q)) = f.world.next_given_to() {
        kinds.push((q.event.kind, to));
    }
    // The follower, outside the party, is told nothing of what leaves it (`CCCreature::OnItemRemoved` 0x006A2FA0).
    assert_eq!(kinds.iter().filter(|k| k.0 == EVENT_INVENTORY_REMOVED).count(), 0);
    assert_eq!(
        kinds
            .iter()
            .filter(|k| k.0 == EVENT_INVENTORY_ADDED && k.1 == chest)
            .count(),
        3
    );
    assert_eq!(f.world.get(chest).unwrap().inventory.len(), 3);
}

#[test]
fn a_weapon_set_switch_unequips_each_old_item() {
    // 0x007977D0 phase 1: the old set's items out of their slots, an UNEQUIP each.
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    let shield = made(&mut w, 6);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, 1);
    assert_eq!(sent(f.world, 12, c), 2);
    assert!(f.world.get(c).unwrap().equipped.is_empty());
    assert_eq!(f.world.get(c).unwrap().weapon_sets.get(&(0, SLOT_MAIN)), Some(&sword));
}

#[test]
fn a_weapon_set_switch_equips_each_new_item_before_the_set_turns() {
    // 0x007977D0 phase 2: the new set's items are equipped with set -1 (0x007F4E70's key), so the add callback
    // 0x00797D10 runs the on-equip 0x006C16E0 for each (an EQUIP); the active set is set after (0x00797A6B).
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    let shield = made(&mut w, 6);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, 1));
    assert!(f.equip(c, shield, SLOT_OFFHAND, 1));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, 1);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 2);
    assert_eq!(active_set(f.world, c), 1);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, 0);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 2);
}

/// `Equipment::OnItemAdded` (0x00797D10): an item added to the active set gets the creature's on-equip (`OnItemEquipped`
/// 0x006C16E0, CALL at 0x00797D5A), whose EQUIP reaches the creature.
#[test]
fn equipment_on_item_added_0x00797d10_the_active_set_runs_the_on_equip() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, sword, SLOT_MAIN, active_set(f.world, c)));
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 1);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
}

/// `Equipment::OnItemAdded` (0x00797D10): an item added to a set that is not the active one only has its place stored
/// (item +0x4E8, 0x00797D78): no on-equip, so no EQUIP, and it waits in that set.
#[test]
fn equipment_on_item_added_0x00797d10_a_stowed_set_runs_no_on_equip() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(active_set(f.world, c), 0);
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, sword, SLOT_MAIN, 1));
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), None);
    assert_eq!(o.weapon_sets.get(&(1, SLOT_MAIN)), Some(&sword));
}

/// `Equipment::OnItemAdded` (0x00797D10): a set not below the set count (`GetSetCount` 0x007977B0, `JC` at 0x00797D32) is
/// the active set (0x00797D37), so the item gets the on-equip.
#[test]
fn equipment_on_item_added_0x00797d10_a_set_past_the_count_is_the_active_one() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, sword, SLOT_MAIN, 7));
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 1);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
}

/// `Equipment::OnItemAdded` (0x00797D10): an added item whose bitm_base `Ammo` is not 0 (a shortbow's, arrows) with the
/// set's RANGEDAMMO empty has ammunition of that base item made (`MakeAmmunition` 0x006A0750, CALL at 0x00797DF4) and
/// put in RANGEDAMMO.
#[test]
fn equipment_on_item_added_0x00797d10_a_launcher_makes_its_ammunition() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bow = made(&mut w, 19);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, bow, SLOT_MAIN, -1));
    let ammo = in_slot(f.world, c, SLOT_RANGEDAMMO, 0).expect("arrows made for the bow");
    assert!(f.is_made(ammo));
    assert_eq!(f.item(ammo).unwrap().base_item, 27);
}

/// `Equipment::OnItemAdded` (0x00797D10): a RANGEDAMMO that already holds the launcher's ammunition base item (`CMP EDX,
/// ECX; JZ` at 0x00797DE7) makes nothing: the real arrows stay and none are made.
#[test]
fn equipment_on_item_added_0x00797d10_ammunition_of_the_base_item_already_there_makes_none() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let arrows = made(&mut w, 27);
    let bow = made(&mut w, 19);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, -1));
    assert!(f.equip(c, bow, SLOT_MAIN, -1));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(arrows));
    assert!(!f.is_made(arrows));
}

/// `Equipment::OnItemAdded` (0x00797D10): another base item's ammunition in RANGEDAMMO (bolts under a shortbow) has arrows
/// made; the made arrows' equip (`MakeAmmunition`'s `Equip` 0x006BC7F0) moves the bolts out to the pack.
#[test]
fn equipment_on_item_added_0x00797d10_another_base_items_ammunition_is_replaced() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bolts = made(&mut w, 28);
    let bow = made(&mut w, 19);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, bolts, SLOT_RANGEDAMMO, -1));
    assert!(f.equip(c, bow, SLOT_MAIN, -1));
    let ammo = in_slot(f.world, c, SLOT_RANGEDAMMO, 0).unwrap();
    assert_ne!(ammo, bolts);
    assert!(f.is_made(ammo));
    assert_eq!(f.item(ammo).unwrap().base_item, 27);
    assert!(f.world.backpack(c).contains(&bolts));
}

/// `Equipment::OnItemAdded` (0x00797D10) takes nothing off before `MakeAmmunition` (0x006A0750): where the made arrows are
/// refused by the slot (their DefaultResource template is damaged, so `CanEquipItemInSlot` 0x006AF630 answers 2), the
/// bolts already in RANGEDAMMO stay there.
#[test]
fn equipment_on_item_added_0x00797d10_refused_ammunition_leaves_the_old_in_place() {
    let mut data = Tables::new();
    data.strings
        .insert((BITM_BASE, "defaultresource".into(), 27), "broken_arrows".into());
    data.items.insert(
        "broken_arrows".into(),
        ItemTemplate {
            base_item: 27,
            stack: 1,
            damaged: true,
            ability: -1,
            ..Default::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let bolts = made(&mut w, 28);
    let bow = made(&mut w, 19);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, bolts, SLOT_RANGEDAMMO, -1));
    assert!(f.equip(c, bow, SLOT_MAIN, -1));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(bolts));
    assert!(!f.world.backpack(c).contains(&bolts));
}

/// `Equipment::OnItemAdded` (0x00797D10): the launcher is the item added, and the set its own (`MakeAmmunition`'s set
/// is the add's, 0x00797DEE): a shortbow put in a stowed set has arrows made in that set's RANGEDAMMO, none in the active
/// set's.
#[test]
fn equipment_on_item_added_0x00797d10_a_stowed_launcher_makes_ammunition_in_its_own_set() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bow = made(&mut w, 19);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, bow, SLOT_MAIN, 1));
    let ammo = in_slot(f.world, c, SLOT_RANGEDAMMO, 1).expect("arrows made in the stowed set");
    assert!(f.is_made(ammo));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
}

/// `Equipment::OnItemAdded` (0x00797D10): an item whose `Ammo` is 0 (a longsword) makes no ammunition (`JZ` at 0x00797DAA).
#[test]
fn equipment_on_item_added_0x00797d10_an_item_without_ammo_makes_none() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), None);
}

/// `Equipment::OnItemAdded` (0x00797D10) is the one ammunition step of every equipment add, a load's too (`make_ammo`
/// after the restore): a restored shortbow has arrows made, and where the slot refuses them (a damaged DefaultResource
/// template) bolts restored in RANGEDAMMO stay there, nothing taken off first (0x00797DD3..0x00797DF4).
#[test]
fn equipment_on_item_added_0x00797d10_a_loads_adds_run_the_same_ammunition_step() {
    let worn = |w: &mut World, c: u32, slot: i32, item: u32| {
        w.get_mut(c).unwrap().equipped.insert(slot, item);
        w.get_mut(item).unwrap().item.as_mut().unwrap().owner = c;
    };
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bow = made(&mut w, 19);
    worn(&mut w, c, SLOT_MAIN, bow);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    make_ammo(&mut f, c);
    let ammo = in_slot(f.world, c, SLOT_RANGEDAMMO, 0).expect("arrows made for the restored bow");
    assert!(f.is_made(ammo));
    assert_eq!(f.item(ammo).unwrap().base_item, 27);

    let mut data = Tables::new();
    data.strings
        .insert((BITM_BASE, "defaultresource".into(), 27), "broken_arrows".into());
    data.items.insert(
        "broken_arrows".into(),
        ItemTemplate {
            base_item: 27,
            stack: 1,
            damaged: true,
            ability: -1,
            ..Default::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let bolts = made(&mut w, 28);
    let bow = made(&mut w, 19);
    worn(&mut w, c, SLOT_MAIN, bow);
    worn(&mut w, c, SLOT_RANGEDAMMO, bolts);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    make_ammo(&mut f, c);
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(bolts));
    assert!(!f.world.backpack(c).contains(&bolts));
}

/// `SlotItemIteratorImpl::Key` (0x007F4E70): the key of a stored item is its own slot (the map entry's, 0x00764440, into
/// +8 at 0x007F4E8B), so a switch puts each item of the new set back where it was stored: of two longswords, the one
/// stored in the off hand comes back to the off hand, not into the main hand, the first slot it fits.
#[test]
fn slot_item_iterator_key_0x007f4e70_a_stored_item_comes_back_to_its_own_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    // A longsword fits both hands (EquippableSlots 3): stored in the off hand, it must come back to the off hand.
    let main = made(&mut w, LONGSWORD);
    let off = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, main, SLOT_MAIN, 1));
    assert!(f.equip(c, off, SLOT_OFFHAND, 1));
    f.switch_weapon_set(c, 1);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&main));
    assert_eq!(o.equipped.get(&SLOT_OFFHAND), Some(&off));
}

/// Fixture: `Tables::new`'s base items: a longsword (main or off hand), a greatsword (EquippableSlots 1, two-handed), a kite
/// shield (off hand) and light boots (slot 6).
const LONGSWORD: i32 = 2;
const GREATSWORD: i32 = 5;
const KITE_SHIELD: i32 = 6;
const LIGHT_BOOTS: i32 = 1;

/// Where in the log the first `kind` sent to `c` stands.
fn sent_at(w: &World, kind: i32, c: u32) -> Option<usize> {
    w.raised_now.iter().position(|(to, q)| *to == c && q.event.kind == kind)
}

/// `OnItemEquipped` (0x006C16E0, 0x006C1724-0x006C1757): a two-handed item has what the active set's off hand holds unequipped
/// (`CCCreature::Unequip`, CALL at 0x006C174E): the shield goes to the backpack, its UNEQUIP before the greatsword's EQUIP.
#[test]
fn on_item_equipped_0x006c16e0_a_two_hander_unequips_the_active_off_hand_before_its_equip() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (shield, great) = (made(&mut w, KITE_SHIELD), made(&mut w, GREATSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, great, SLOT_MAIN, -1));
    assert_eq!(held(f.world, c, SLOT_MAIN), Some(great));
    assert_eq!(held(f.world, c, SLOT_OFFHAND), None);
    assert!(f.world.backpack(c).contains(&shield));
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 1);
    let (off, on) = (sent_at(f.world, EVENT_UNEQUIP, c), sent_at(f.world, EVENT_EQUIP, c));
    assert!(off.unwrap() < on.unwrap(), "the off hand's UNEQUIP comes first");
}

/// 0x006C175C-0x006C17A1: an item put in the off hand has a two-handed main hand unequipped (CALL at 0x006C1798); a
/// one-handed main hand stays.
#[test]
fn on_item_equipped_0x006c16e0_an_off_hand_item_unequips_a_two_handed_main_hand_only() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (great, sword, shield) = (
        made(&mut w, GREATSWORD),
        made(&mut w, LONGSWORD),
        made(&mut w, KITE_SHIELD),
    );
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, great, SLOT_MAIN, -1));
    assert!(f.equip(c, sword, SLOT_OFFHAND, -1));
    assert_eq!(held(f.world, c, SLOT_MAIN), None);
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(sword));
    assert!(f.world.backpack(c).contains(&great));
    // A one-handed main hand: the shield goes beside it.
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert_eq!(held(f.world, c, SLOT_MAIN), Some(sword));
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(shield));
}

/// The equipment's add runs the on-equip for the active set alone (0x00797D10): a two-hander put in a stowed set unequips
/// nothing, neither that set's off hand nor the active set's, and raises no EQUIP.
#[test]
fn on_item_equipped_0x006c16e0_a_stowed_sets_two_hander_unequips_nothing() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (worn, stowed, great) = (
        made(&mut w, KITE_SHIELD),
        made(&mut w, KITE_SHIELD),
        made(&mut w, GREATSWORD),
    );
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, worn, SLOT_OFFHAND, -1));
    assert!(f.equip(c, stowed, SLOT_OFFHAND, 1));
    f.log.clear();
    f.world.take_raised_now();
    assert!(f.equip(c, great, SLOT_MAIN, 1));
    let o = f.world.get(c).unwrap();
    assert_eq!(o.weapon_sets.get(&(1, SLOT_MAIN)), Some(&great));
    assert_eq!(o.weapon_sets.get(&(1, SLOT_OFFHAND)), Some(&stowed));
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(worn));
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
}

/// 0x006C17B0: the item's wearer is the creature; 0x006C17C7-0x006C17ED: outside a load its stats go on (the kite shield's
/// defense, 5 for leather, whose Defense rule 0 counts as 1).
#[test]
fn on_item_equipped_0x006c16e0_sets_the_wearer_and_adds_the_stats() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, KITE_SHIELD);
    w.get_mut(shield).unwrap().item.as_mut().unwrap().material = 60;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert_eq!(f.item(shield).unwrap().owner, c);
    let defense = crate::game::combat::property(f.world.get(c).unwrap(), 10, crate::world::properties::MODIFIER);
    assert_eq!(defense, 5.0);
}

/// `CAppearance::SetSlotFromItem` (0x00748DA0, CALL at 0x006C1801): the appearance slot the main hand maps to holds the
/// item's base item.
#[test]
fn on_item_equipped_0x006c16e0_writes_the_appearance_slot_from_the_item() {
    use crate::animation::character::slot_of_inventory_slot;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    let looks = &f.world.get(c).unwrap().creature.slot_looks;
    assert_eq!(
        looks.get_slot_base_item(slot_of_inventory_slot(SLOT_MAIN)),
        LONGSWORD as u16
    );
}

/// 0x006C1889-0x006C1893: a ghost's (+0xC90) item put in a hand slot gets the ghost visual (`ApplyGhostVfxToItem`); an item
/// in another slot (0x006C1855 not taken) does not.
#[test]
fn on_item_equipped_0x006c16e0_a_ghosts_hand_item_gets_the_ghost_effect_and_other_gear_not() {
    use crate::game::effects::GHOST_ABILITY;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    w.get_mut(c).unwrap().state.insert("ghost", 1);
    let (sword, boots) = (made(&mut w, LONGSWORD), made(&mut w, LIGHT_BOOTS));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.equip(c, boots, 6, -1));
    let abilities = |w: &World, item: u32| {
        w.get(item)
            .unwrap()
            .effects
            .iter()
            .map(|e| e.ability)
            .collect::<Vec<_>>()
    };
    assert!(abilities(f.world, sword).contains(&GHOST_ABILITY));
    assert!(!abilities(f.world, boots).contains(&GHOST_ABILITY));
}

/// 0x006C1868-0x006C1881: a stealthed (+0x7F0) member of the party (+0x4F8, the hero) has its hand item marked by the stealth
/// (`ApplyHandItemStealth`); a stealthed creature outside the party does not.
#[test]
fn on_item_equipped_0x006c16e0_a_stealthed_party_members_hand_item_gets_the_stealth_effect() {
    use crate::game::effects::STEALTH_ABILITY;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let hero = w.hero();
    for o in [hero, c] {
        w.get_mut(o).unwrap().state.insert("stealth", 1);
    }
    let (mine, theirs) = (made(&mut w, LONGSWORD), made(&mut w, LONGSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(hero, mine, SLOT_MAIN, -1));
    assert!(f.equip(c, theirs, SLOT_MAIN, -1));
    let abilities = |w: &World, item: u32| {
        w.get(item)
            .unwrap()
            .effects
            .iter()
            .map(|e| e.ability)
            .collect::<Vec<_>>()
    };
    assert!(abilities(f.world, mine).contains(&STEALTH_ABILITY));
    assert!(!abilities(f.world, theirs).contains(&STEALTH_ABILITY));
}

/// The hand item's treatment (0x006C1855-0x006C1893) comes after the model's rebuild (`SetAppearance`, CALL at 0x006C1841,
/// whose `BuildModel` stops and replays the hand items' effects for a combat humanoid, 0x006BDD7E): the ghost effect just
/// added is not there for the rebuild to replay, so its visual starts once.
#[test]
fn on_item_equipped_0x006c16e0_adds_the_hand_items_effect_after_the_models_rebuild() {
    use crate::game::effects::GHOST_ABILITY;
    let mut data = Tables::new();
    // Appearance 1: a combat humanoid whose model kind is not the row 0's.
    data.strings.insert(
        (TABLE_APPEARANCE, "combatmodeltree".into(), 1),
        "combat_humanoid.anb".into(),
    );
    let (mut w, c) = rigged(&data);
    {
        let o = w.get_mut(c).unwrap();
        o.appearance = 1;
        o.active = true;
        o.state.insert("ghost", 1);
    }
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    let ghost: Vec<i32> = f
        .world
        .get(sword)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.ability == GHOST_ABILITY)
        .map(|e| e.id)
        .collect();
    assert_eq!(ghost.len(), 1);
    let started = f
        .world
        .visuals
        .shown()
        .iter()
        .filter(|(holder, id, _)| *holder == sword && *id == ghost[0])
        .count();
    assert_eq!(
        started, 1,
        "the rebuild does not replay the effect the on-equip adds after it"
    );
}

/// A load's on-equip (the Equipment loader's add, 0x00797D10) gives a hand item its treatment too: 0x006C1855-0x006C1893
/// lie outside the +0xC58 test (0x006C17CE) that keeps the stats off, and the creature's ghost flag is read before its
/// equipment (0x006BED8A, then 0x006BEF69 of 0x006BE980). A stowed set's item runs no on-equip and gets none.
#[test]
fn on_item_equipped_0x006c16e0_a_loads_on_equip_gives_a_ghosts_hand_item_the_ghost_effect() {
    use crate::game::effects::GHOST_ABILITY;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    w.get_mut(c).unwrap().state.insert("ghost", 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..SavedItem::default()
    };
    let held = restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 0,
        },
    )
    .unwrap();
    let stowed = restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 1,
        },
    )
    .unwrap();
    let ghosts = |w: &World, item: u32| {
        w.get(item)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.ability == GHOST_ABILITY)
            .count()
    };
    assert_eq!(ghosts(f.world, held), 1);
    assert_eq!(ghosts(f.world, stowed), 0);
}

/// `OnItemUnequipped` (0x006C19F0): the item's stats come off its wearer (`ApplyItemStats` with scale -1, 0x006C1A5D): the
/// kite shield's defense goes back to 0.
#[test]
fn on_item_unequipped_0x006c19f0_takes_the_items_stats_off() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, KITE_SHIELD);
    w.get_mut(shield).unwrap().item.as_mut().unwrap().material = 60;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let defense = |w: &World| crate::game::combat::property(w.get(c).unwrap(), 10, crate::world::properties::MODIFIER);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert_eq!(defense(f.world), 5.0);
    assert!(f.unequip(c, shield));
    assert_eq!(held(f.world, c, SLOT_OFFHAND), None);
    assert_eq!(defense(f.world), 0.0);
}

/// 0x006C1A6F-0x006C1A84: the appearance slot is cleared (`ClearInventorySlot` 0x007489C0) unless the creature is dead with a
/// body bag holding loot (`HasLootableBodyBag` 0x006AB100), whose slot keeps the item's look.
#[test]
fn on_item_unequipped_0x006c19f0_clears_the_appearance_slot_unless_a_lootable_corpse() {
    use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let look = |w: &World| {
        w.get(c)
            .unwrap()
            .creature
            .slot_looks
            .get_slot_base_item(slot_of_inventory_slot(SLOT_MAIN))
    };
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.unequip(c, sword));
    assert_eq!(look(f.world), NO_BASE_ITEM);
    // Dead, with an item in its bag: the slot keeps the sword's look.
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    f.world.set_dead_for_test(c, true);
    f.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    let loot = made(f.world, LONGSWORD);
    f.put_in(bag, loot);
    assert!(f.unequip(c, sword));
    assert_eq!(look(f.world), LONGSWORD as u16);
}

/// 0x006C1A28: the item's wearer (+0x4A8) is set to none, so an item taken off has no wearer.
#[test]
fn on_item_unequipped_0x006c19f0_leaves_the_item_no_wearer() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert_eq!(f.wearer(sword), Some(c));
    assert!(f.unequip(c, sword));
    assert_eq!(f.wearer(sword), None);
}

/// 0x006C1A3E, 0x006C1A5D: the effects the item made on its wearer (`RemoveCreatedEffects`: creator the item, duration
/// type 4) come off, then its stats (`ApplyItemStats` with scale -1); the wearer holds nothing of either item after.
#[test]
fn on_item_unequipped_0x006c19f0_takes_the_created_effects_and_the_stats_off() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let robe = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("wise_robe.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(robe)] = robe[..] else { panic!("{robe:?}") };
    let shield = made(&mut w, KITE_SHIELD);
    w.get_mut(shield).unwrap().item.as_mut().unwrap().material = 60;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let created = |w: &World, item: u32| {
        let listed = &w.get(c).unwrap().effects;
        listed.iter().filter(|e| e.creator == item && !e.invalid).count()
    };
    let defense = |w: &World| crate::game::combat::property(w.get(c).unwrap(), 10, crate::world::properties::MODIFIER);
    assert!(f.equip(c, robe, SLOT_INVALID, -1));
    let robed = defense(f.world);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert_eq!((created(f.world, robe), defense(f.world)), (1, robed + 5.0));
    assert!(f.unequip(c, shield));
    assert_eq!((created(f.world, robe), defense(f.world)), (1, robed));
    assert!(f.unequip(c, robe));
    assert_eq!((created(f.world, robe), defense(f.world)), (0, 0.0));
}

/// `CALL EDX` at 0x006C1A6B (`SEffectsHolder::RemoveAllEffects` 0x007A1710 on the item's own holder): the item's effects are
/// stopped but stay on its record, so the next equip plays them again.
#[test]
fn on_item_unequipped_0x006c19f0_keeps_the_items_own_effects_on_its_record() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let boots = made(&mut w, LIGHT_BOOTS);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, boots, 6, -1));
    f.add_item_visual_effect(boots, 77);
    let id = f.world.get(boots).unwrap().effects[0].id;
    assert!(f.unequip(c, boots));
    assert_eq!(f.world.get(boots).unwrap().effects.len(), 1);
    assert_eq!(f.world.get(boots).unwrap().effects[0].id, id);
    f.world.visuals.forget_shown();
    assert!(f.equip(c, boots, 6, -1));
    assert_eq!(f.world.visuals.shown(), [(boots, id, 77)]);
}

/// 0x006C1AC7 (`RefreshWieldedWeapons` 0x006A6640 for the slot, inside the block `HasLootableBodyBag` skips at 0x006C1A76): a
/// drawn main hand whose weapon is taken off is sheathed, the weapon trees asked moved; a dead creature with loot in its body
/// bag keeps its hands as they were and is asked no trees.
#[test]
fn on_item_unequipped_0x006c19f0_refreshes_the_wielded_weapons_unless_a_lootable_corpse() {
    use crate::world::properties::TreeOrder;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let draw = |w: &mut World| {
        let o = w.get_mut(c).unwrap();
        crate::world::creature::drawn_weapons::equip_animation_event(o, 3);
        o.creature.tree_orders.clear();
    };
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    draw(f.world);
    assert!(f.unequip(c, sword));
    let o = f.world.get(c).unwrap();
    assert!(!o.creature.combat.main_hand_drawn());
    assert!(
        o.creature
            .tree_orders
            .contains(&TreeOrder::WeaponTrees { equip: false })
    );
    // Dead, with an item in its bag: the hand stays drawn and no tree is asked.
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    draw(f.world);
    f.world.set_dead_for_test(c, true);
    f.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    let loot = made(f.world, LONGSWORD);
    f.put_in(bag, loot);
    assert!(f.unequip(c, sword));
    let o = f.world.get(c).unwrap();
    assert!(o.creature.combat.main_hand_drawn());
    assert!(o.creature.tree_orders.is_empty());
}

#[test]
fn a_weapon_set_switch_moves_an_item_the_creature_cannot_equip_to_the_backpack() {
    // 0x007977D0 phase 2: `CCCreature::Equip` answering 0 (CALL 0x007979C5, the zero test) sends the item to the backpack
    // under the flags |= 0x10 (0x007979EB).
    /// Fixture: the sword's base item (longsword, `Tables::new`).
    const SWORD: i32 = 2;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, SWORD);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, 1));
    }
    // The sword's base item now fits no slot.
    /// Fixture: an EquippableSlots mask with no bit set.
    const NO_SLOTS: i32 = 0;
    let mut refusing = Tables::new();
    refusing
        .ints
        .insert((BITM_BASE, "equippableslots".into(), SWORD), NO_SLOTS);
    let mut f = Functions::new(&mut w);
    f.data = Some(&refusing);
    f.switch_weapon_set(c, 1);
    let o = f.world.get(c).unwrap();
    assert!(o.equipped.is_empty() && o.weapon_sets.is_empty());
    assert_eq!(active_set(f.world, c), 1);
    assert!(f.world.get(f.world.pack_of(c)).unwrap().inventory.contains(&sword));
}

/// `Equipment::SwitchToSet` (0x007977D0): a set not below `GetSetCount` (0x007977B0, the `JNC` at 0x0079780C) returns at
/// once: nothing moves, no event, the active set stays.
#[test]
fn switch_to_set_0x007977d0_a_set_past_the_count_changes_nothing() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (first, second) = (made(&mut w, LONGSWORD), made(&mut w, LONGSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, first, SLOT_MAIN, 0));
    assert!(f.equip(c, second, SLOT_MAIN, 1));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, SETS);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    assert_eq!(active_set(f.world, c), 0);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&first));
    assert_eq!(o.weapon_sets.get(&(1, SLOT_MAIN)), Some(&second));
}

/// `Equipment::SwitchToSet` (0x007977D0): a switch to the set already active (the compare with the attribute at
/// 0x0079781E) returns at once: the worn items stay, with no UNEQUIP or EQUIP.
#[test]
fn switch_to_set_0x007977d0_the_active_set_changes_nothing() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (sword, shield) = (made(&mut w, LONGSWORD), made(&mut w, KITE_SHIELD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, 0);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&sword));
    assert_eq!(o.equipped.get(&SLOT_OFFHAND), Some(&shield));
    assert!(o.weapon_sets.is_empty());
}

/// `Equipment::SwitchToSet` (0x007977D0) phase 1: each item worn is filed in the old set's storage under the slot it was worn
/// in (`TryAddItem` 0x0079790B with the iterator's key), so a switch back puts a longsword worn in the off hand back in the
/// off hand, not the main hand it also fits.
#[test]
fn switch_to_set_0x007977d0_an_old_item_is_stored_under_its_own_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_OFFHAND, -1));
    f.switch_weapon_set(c, 1);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.weapon_sets.get(&(0, SLOT_OFFHAND)), Some(&sword));
    assert_eq!(o.weapon_sets.get(&(0, SLOT_MAIN)), None);
    f.switch_weapon_set(c, 0);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_OFFHAND), Some(&sword));
    assert_eq!(o.equipped.get(&SLOT_MAIN), None);
}

/// Test script: prints `GetActiveWeaponSet(OBJECT_SELF)` for whatever event it is run on.
fn active_set_printer() -> Script {
    Script::assemble(
        "creature_core",
        vec![
            Op::Const(Value::Int(0)),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::names::GET_ACTIVE_WEAPON_SET,
                args: 1,
            },
            Op::Action {
                command: crate::scripting::commands::names::INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: crate::scripting::commands::names::PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ],
    )
}

/// Scripts by name, for a test.
struct ScriptTable(HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for ScriptTable {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// `Equipment::SwitchToSet` (0x007977D0): the new set's items are equipped (phase 2, `CCCreature::Equip` 0x007979E4) before
/// the active-set attribute is set (0x00797A6B-0x00797A79), so the creature's EQUIP handler reads the old set as active.
#[test]
fn switch_to_set_0x007977d0_an_equip_handler_reads_the_old_set_as_active() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (sword, shield) = (made(&mut w, LONGSWORD), made(&mut w, KITE_SHIELD));
    let mut scripts = ScriptTable(HashMap::from([(
        "creature_core".to_string(),
        Arc::new(active_set_printer()),
    )]));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, 1));
    assert!(f.equip(c, shield, SLOT_OFFHAND, 1));
    f.scripts = Some(&mut scripts);
    f.log.clear();
    f.world.take_raised_now();
    // Set 0 is empty, so no UNEQUIP runs; each of the two EQUIPs prints the set it reads as active.
    f.switch_weapon_set(c, 1);
    assert!(f.log.iter().filter(|l| *l == "0").count() >= 2, "{:?}", f.log);
    assert!(!f.log.iter().any(|l| l == "1"), "{:?}", f.log);
    assert_eq!(active_set(f.world, c), 1);
}

/// `Equipment::SwitchToSet` (0x007977D0): the global flags have 0x2 set for the whole switch (0x00797833), so neither the
/// moves out of the slots nor the equips raise INVENTORY_ADDED or INVENTORY_REMOVED, for a party member too.
#[test]
fn switch_to_set_0x007977d0_raises_no_inventory_event() {
    let data = Tables::new();
    let (mut w, c, _) = two_members(&data);
    let (old, new) = (made(&mut w, LONGSWORD), made(&mut w, LONGSWORD));
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, old, SLOT_MAIN, 0));
        assert!(f.equip(c, new, SLOT_MAIN, 1));
    }
    while w.next_given_to().is_some() {}
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, 1);
    assert_eq!(sent(f.world, EVENT_INVENTORY_ADDED, c), 0);
    assert_eq!(sent(f.world, EVENT_INVENTORY_REMOVED, c), 0);
    let mut kinds = Vec::new();
    while let Some((_, q)) = f.world.next_given_to() {
        kinds.push(q.event.kind);
    }
    assert!(
        !kinds.contains(&EVENT_INVENTORY_ADDED) && !kinds.contains(&EVENT_INVENTORY_REMOVED),
        "{kinds:?}"
    );
}

/// `Equipment::SwitchToSet` (0x007977D0): the global flags have 0x200 set for the whole switch (0x00797833), so taking a bow
/// out of its slot does not destroy its set's made ammunition (`DestroyMadeAmmo` in the remove callback 0x00797E20). The
/// made arrows are stored with the bow in set 0, and nothing is made for the empty set 1.
#[test]
fn switch_to_set_0x007977d0_keeps_made_ammunition_and_makes_none() {
    /// Fixture: `Tables::new`'s shortbow, whose `Ammo` is arrows.
    const BOW: i32 = 19;
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bow = made(&mut w, BOW);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, bow, SLOT_MAIN, -1));
    let arrows = in_slot(f.world, c, SLOT_RANGEDAMMO, 0).expect("made with the bow");
    f.switch_weapon_set(c, 1);
    assert!(f.world.get(arrows).is_some());
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), Some(bow));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(arrows));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 1), None);
}

/// `Equipment::SwitchToSet` (0x007977D0): the global flags saved at 0x0079782F are put back at 0x00797A7F, whatever the
/// switch set in between (0x202, and 0x10 around a refused item's move).
#[test]
fn switch_to_set_0x007977d0_puts_the_global_flags_back() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, LONGSWORD);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    f.world.inventory_flags = NO_ALERT;
    f.switch_weapon_set(c, 1);
    assert_eq!(f.world.inventory_flags, NO_ALERT);
    assert_eq!(active_set(f.world, c), 1);
}

/// `Equipment::SwitchToSet` (0x007977D0): phase 1 files the old set's shield away before phase 2 equips the new set's
/// greatsword, so the two-hander's on-equip (0x006C16E0, which unequips the active off hand) finds the off hand empty: the
/// shield stays in set 0's storage, not in the backpack, and no UNEQUIP comes after the shield's own.
#[test]
fn switch_to_set_0x007977d0_a_new_two_hander_leaves_the_old_shield_stored() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (shield, great) = (made(&mut w, KITE_SHIELD), made(&mut w, GREATSWORD));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert!(f.equip(c, great, SLOT_MAIN, 1));
    f.log.clear();
    f.world.take_raised_now();
    f.switch_weapon_set(c, 1);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 1);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 1);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&great));
    assert_eq!(o.weapon_sets.get(&(0, SLOT_OFFHAND)), Some(&shield));
    assert!(!f.world.backpack(c).contains(&shield));
}

#[test]
fn a_corpse_with_loot_in_its_bag_keeps_its_weapon_style_through_an_unequip() {
    // 0x006AB100: dead and a body bag (+0x790) with loot or items skips the recompute (0x006C1A6F).
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
    let sword = made(&mut w, 2);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().droppable = false;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert_eq!(f.weapon_style(c), 1);
    // Dead, a bag with nothing in it and nothing to loot: it recomputes.
    f.world.set_dead_for_test(c, true);
    f.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    assert!(f.unequip(c, sword));
    assert_eq!(f.weapon_style(c), 0);
    // With an item in the bag the style is kept until a recompute that is not skipped.
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert_eq!(f.weapon_style(c), 1);
    let loot = made(f.world, 2);
    f.put_in(bag, loot);
    assert!(f.unequip(c, sword));
    assert_eq!(f.weapon_style(c), 1);
    // A living creature recomputes whatever the bag holds.
    f.world.set_dead_for_test(c, false);
    assert!(f.equip(c, sword, SLOT_MAIN, -1));
    assert!(f.unequip(c, sword));
    assert_eq!(f.weapon_style(c), 0);
}

/// `Equipment::Load` (0x00797F70) sets the saved active set (0x3F5A, 0x00797FA6) before it loads the items (0x00797FB0): with
/// set 1 active, set 1's sword is worn and works the style out, and set 0's is kept stowed in its set.
#[test]
fn equipment_load_0x00797f70_sets_the_active_set_before_the_items() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    w.get_mut(c)
        .unwrap()
        .state
        .insert(crate::world::state::object::WEAPON_SET, 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..SavedItem::default()
    };
    let stowed = restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 0,
        },
    )
    .unwrap();
    assert_eq!(f.weapon_style(c), 0);
    let worn = restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 1,
        },
    )
    .unwrap();
    assert_eq!(f.weapon_style(c), 1);
    let o = f.world.get(c).unwrap();
    assert_eq!(o.equipped.get(&SLOT_MAIN), Some(&worn));
    assert_eq!(o.weapon_sets.get(&(0, SLOT_MAIN)), Some(&stowed));
}

#[test]
fn a_load_works_the_style_out_as_the_on_equip_of_the_active_sets_items() {
    // 0x00797F70: the active set first, then the items; the style is not saved (ITEMS.md, a9c9692).
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = |resref: &str| SavedItem {
        resref: resref.into(),
        stack: 1,
        ..SavedItem::default()
    };
    // A stowed set's sword (set 1, the active set 0): no on-equip, no style.
    restore_item(
        &mut f,
        c,
        &saved("sword"),
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 1,
        },
    );
    assert_eq!(f.weapon_style(c), 0);
    // The active set's: its on-equip works it out.
    restore_item(
        &mut f,
        c,
        &saved("sword"),
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 0,
        },
    );
    assert_eq!(f.weapon_style(c), 1);
    restore_item(
        &mut f,
        c,
        &saved("sword"),
        Holding::Slot {
            slot: SLOT_OFFHAND,
            set: 0,
        },
    );
    assert_eq!(f.weapon_style(c), 2);
}

#[test]
fn a_load_raises_equip_for_the_worn_items_of_the_active_set_only() {
    // A save lists no effect for a party-pool member, so what its worn items give it (an item set's bonus, ability 200253)
    // comes from EQUIP, which the Equipment loader's add callback delivers for each item of the active set
    // (0x00797D10 -> OnItemEquipped 0x006C16E0; #422). A stowed set's item and a pack item raise none.
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..SavedItem::default()
    };
    restore_item(&mut f, c, &saved, Holding::Pack);
    restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 1,
        },
    );
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
    restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 0,
        },
    );
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 1);
}

#[test]
fn a_restored_items_stacking_group_is_kept_in_a_pack_and_not_in_equipment() {
    // A container item's Position y is its StackingGroupID (+0x600; DAOLib dev/SAVES.md): kept as read in a backpack; in
    // equipment the y is the weapon set, so it is not a group.
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "sword".into(),
        stack: 1,
        props: ItemProps {
            stacking_group: 3.0,
            ..ItemProps::default()
        },
        ..SavedItem::default()
    };
    let packed = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    let worn = restore_item(
        &mut f,
        c,
        &saved,
        Holding::Slot {
            slot: SLOT_MAIN,
            set: 1,
        },
    )
    .unwrap();
    assert_eq!(
        f.world.get(packed).unwrap().item.as_ref().unwrap().props.stacking_group,
        3.0
    );
    assert_eq!(
        f.world.get(worn).unwrap().item.as_ref().unwrap().props.stacking_group,
        0.0
    );
}

#[test]
fn build_model_0x006bdc70_only_a_changed_appearance_works_the_style_out_again() {
    // SetAppearance 0x006C1400 -> 0x006BDC70 -> 0x006B8D40 at 0x006BE1F8, inside the changed branch (0x006BE004): a creature
    // whose appearance failed the gate while its sword was equipped has the sword's style once the appearance is a
    // humanoid's; a rebuild with the appearance as it is (a race's, a heraldry's, a material's) jumps past it (0x006BE008).
    let mut data = Tables::new();
    data.strings.insert(
        (TABLE_APPEARANCE, "combatmodeltree".into(), 1),
        "combat_humanoid.anb".into(),
    );
    let (mut w, c) = rigged(&data);
    w.get_mut(c).unwrap().appearance = 4;
    let sword = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
        assert_eq!(f.weapon_style(c), 0);
    }
    let style = |w: &mut World| w.get(c).unwrap().creature.combat.weapon_style().number();
    // SetAppearanceType (178) to a humanoid row.
    call(&mut w, &data, c, SET_APPEARANCE_TYPE, &[O(c), I(1), I(0)]);
    assert_eq!(style(&mut w), 1);
    // Gender (264): nothing for the value it has, the recompute for another (a changed appearance to SetAppearance).
    w.get_mut(c).unwrap().appearance = 4;
    call(&mut w, &data, c, SET_CREATURE_GENDER, &[O(c), I(1)]);
    assert_eq!(style(&mut w), 1);
    w.get_mut(c).unwrap().appearance = 0;
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
    call(&mut w, &data, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert_eq!(style(&mut w), 1);
    // Race (270) keeps the row and the gender: the rebuild is unchanged and the style stays.
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
    call(&mut w, &data, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert_eq!(style(&mut w), 0);
    // SetItemMaterialType (137) and SetItemHeraldry (172) of a worn item: unchanged rebuilds too.
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(sword), I(0x1_05)]);
    assert_eq!(style(&mut w), 0);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().heraldry, 5);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert_eq!(style(&mut w), 0);
    // `CAppearance::SetSlotMaterialType` (0x00747DD0): the main hand's appearance slot (3) holds the new material.
    assert_eq!(w.get(c).unwrap().creature.slot_looks.material[3], 2);
    // An unworn item's does not.
    let spare = made(&mut w, 2);
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(spare), I(3)]);
    assert_eq!(style(&mut w), 0);
}

#[test]
fn a_rune_goes_into_an_empty_slot_and_back_to_the_party() {
    let mut data = Tables::new();
    // A steel longsword: bitm_base's RuneCount 0, materialrules' 2 at its material (60 -> 2).
    data.ints.insert((BITM_BASE, "runecount".into(), 2), 0);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 2), 2);
    // A material materialtypes does not list reads row 0, given one slot here.
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 0), 1);
    let mut w = World::default();
    let hero = w.hero();
    let party = w.party();
    let sword = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, Vec3::ZERO);
    let rune = w.add(ObjectType::Item, "rune", "rune", OBJECT_INVALID, Vec3::ZERO);
    for (id, base, material) in [(sword, 2, 60), (rune, 102, 0)] {
        w.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: base,
            material,
            ..ItemTemplate::default()
        }));
    }
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    // Without ITEM_RUNE_ENABLED, no slot.
    f.fit_runes(sword);
    assert!(f.item(sword).unwrap().runes.is_empty());
    f.world
        .get_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    f.fit_runes(sword);
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    f.put_in(hero, rune);
    assert!(f.world.backpack(party).contains(&rune));
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID, rune]);
    assert!(!f.world.backpack(party).contains(&rune));
    // A filled slot, or one past the count, takes none.
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, rune, 2));
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
    let queued = f.world.queue_len();
    let acquired_events =
        |w: &crate::world::World| w.pending_events().iter().filter(|(_, q)| q.event.kind == 73).count();
    let acquired_before = acquired_events(f.world);
    assert!(crate::game::items::runes::detach_rune(&mut f, sword, 1));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    assert!(f.world.backpack(party).contains(&rune));
    // The add under the flags 0x14 (0x00759C60): no "Items received" alert, the flags put back, INVENTORY_ADDED
    // queued to the controlled creature (0x006313A0 tests 0x2 alone for it).
    assert!(
        !crate::gui::interface_queues::take_items_alert(f.world),
        "no items alert"
    );
    assert_eq!(f.world.inventory_flags, 0);
    // The rune's own ability, new to the pool again as the item re-enters the pack, is announced too
    // (ABILITY_ACQUIRED, `QueueAbilityAcquiredEvent` 0x0071A450), which is not one of those two.
    let acquired = acquired_events(f.world) - acquired_before;
    assert_eq!(f.world.queue_len() - acquired, queued + 1);
    // ADDITEMSUBITEM and REMOVEITEMSUBITEM (the commands 822 and 823, 0x00654E40 and 0x00654F30) send the item the same two messages.
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Object(rune)),
            Op::Const(Value::Object(sword)),
            Op::Action {
                command: ADD_ITEM_SUB_ITEM,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    Machine::default().run(&script, &mut f).unwrap();
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID, rune]);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Int(1)),
            Op::Const(Value::Object(sword)),
            Op::Action {
                command: REMOVE_ITEM_SUB_ITEM,
                args: 2,
            },
            Op::Retn,
        ],
    ));
    Machine::default().run(&script, &mut f).unwrap();
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    // A material with fewer slots destroys the runes past them.
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    f.set_material(sword, 61);
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID]);
    assert!(f.world.get(rune).is_none());
}

/// An item's Cost is counted again by a material change and a rune's attach and detach (0x00755430 from 0x007566DC,
/// 0x00759BF3 and 0x00759DCE): its base cost times its material's multiplier, the runes' own values added.
#[test]
fn a_cost_is_counted_again_when_the_material_or_a_rune_changes() {
    let mut data = Tables::new();
    // Material type 60 is materialrules row 5, a multiplier of 3 and two rune slots; type 61 is row 6, a multiplier of 10.
    data.ints.insert((MATERIAL_TYPES, "material".into(), 60), 5);
    data.ints.insert((MATERIAL_TYPES, "material".into(), 61), 6);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 5), 2);
    data.floats.insert((MATERIAL_RULES, "costmultiplier".into(), 5), 3.0);
    data.floats.insert((MATERIAL_RULES, "costmultiplier".into(), 6), 10.0);
    let mut w = World::default();
    let hero = w.hero();
    let sword = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, Vec3::ZERO);
    let rune = w.add(ObjectType::Item, "rune", "rune", OBJECT_INVALID, Vec3::ZERO);
    for (id, base, cost) in [(sword, 2, 100), (rune, 102, 0)] {
        w.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: base,
            material: 60,
            cost,
            ..ItemTemplate::default()
        }));
    }
    w.get_mut(rune).unwrap().item.as_mut().unwrap().value = 50;
    w.get_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.set_material(sword, 60);
    assert_eq!(f.item(sword).unwrap().value, 300);
    f.put_in(hero, rune);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 0));
    assert_eq!(f.item(sword).unwrap().value, 350);
    f.set_material(sword, 61);
    assert_eq!(
        f.item(sword).unwrap().value,
        1000,
        "no rune slots at the new material: the rune is gone"
    );
    assert!(f.world.get(rune).is_none());
}

/// A longsword with two empty rune slots and a rune item beside it, neither held by anyone.
fn sword_with_two_slots(w: &mut World) -> (u32, u32) {
    let sword = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, Vec3::ZERO);
    let rune = w.add(ObjectType::Item, "rune", "rune", OBJECT_INVALID, Vec3::ZERO);
    for (id, base) in [(sword, 2), (rune, 102)] {
        w.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate {
            base_item: base,
            ..ItemTemplate::default()
        }));
    }
    w.get_mut(sword).unwrap().item.as_mut().unwrap().runes = vec![OBJECT_INVALID; 2];
    (sword, rune)
}

/// 0x00759B7C `CMP EBX,ECX / JNC`: a slot at or past the vector's end takes nothing; the rune stays where it was.
#[test]
fn attach_rune_0x00759b00_refuses_a_slot_past_the_end() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, party) = (w.hero(), w.party());
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.put_in(hero, rune);
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, rune, 2));
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, rune, 7));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    assert!(f.world.backpack(party).contains(&rune));
}

/// 0x00759B84 `CMP [EAX+EBX*4],-1 / JNZ`: a filled slot keeps its rune, and the second rune stays in the backpack.
#[test]
fn attach_rune_0x00759b00_refuses_a_filled_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, party) = (w.hero(), w.party());
    let (sword, first) = sword_with_two_slots(&mut w);
    let second = w.add(ObjectType::Item, "rune2", "rune2", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(second).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 102,
        ..ItemTemplate::default()
    }));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, first, 0));
    f.put_in(hero, second);
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, second, 0));
    assert_eq!(f.item(sword).unwrap().runes, [first, OBJECT_INVALID]);
    assert!(f.world.backpack(party).contains(&second));
}

/// 0x00759B6E `TEST EAX,EAX / JZ`: an item with no rune slots at all takes no rune.
#[test]
fn attach_rune_0x00759b00_refuses_an_item_with_no_slots() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, party) = (w.hero(), w.party());
    let (sword, rune) = sword_with_two_slots(&mut w);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().runes.clear();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.put_in(hero, rune);
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, rune, 0));
    assert!(f.item(sword).unwrap().runes.is_empty());
    assert!(f.world.backpack(party).contains(&rune));
}

/// `GetItemById` (0x00759B9B) null for an id that is no item: `ForScript_RemoveItem` 0x00762100 leaves its byte 0, and the
/// slot stays empty (0x00759BB0).
#[test]
fn attach_rune_0x00759b00_refuses_an_id_that_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let (sword, _) = sword_with_two_slots(&mut w);
    let c = creature(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, c, 0));
    assert!(!crate::game::items::runes::attach_rune(&mut f, sword, 0x7FFF_0000, 0));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
}

/// `ForScript_RemoveItem(rune, -1)` (0x00759BA8) takes a backpack rune out of its holder; its id goes into the slot
/// (0x00759BE4) and the message answers 1 (0x00759BF8).
#[test]
fn attach_rune_0x00759b00_takes_the_rune_out_of_the_backpack_into_the_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, party) = (w.hero(), w.party());
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.put_in(hero, rune);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID, rune]);
    assert!(!f.world.backpack(party).contains(&rune));
}

/// A rune no one holds attaches too: `ForScript_RemoveItem` answers success for an item with no location (0x007621B6).
#[test]
fn attach_rune_0x00759b00_attaches_a_rune_no_one_holds() {
    let data = Tables::new();
    let mut w = World::default();
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 0));
    assert_eq!(f.item(sword).unwrap().runes, [rune, OBJECT_INVALID]);
}

/// An item nobody wears (in a backpack) changes no creature's effects when a rune goes in: the effects steps are skipped
/// for a null wearer (0x00759BC8, 0x00759BE6), though the rune has a passive property.
#[test]
fn attach_rune_0x00759b00_puts_no_effects_on_for_an_unworn_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World| {
        let item = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("wise_robe.uti"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = item[..] else { panic!("{item:?}") };
        item
    };
    let robe = make(&mut w);
    let rune = make(&mut w);
    w.get_mut(robe).unwrap().item.as_mut().unwrap().runes = vec![OBJECT_INVALID];
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, robe, rune, 0));
    assert_eq!(f.item(robe).unwrap().runes, [rune]);
    assert!(willpower_effects(f.world, c).is_empty());
}

/// 0x00759CCE `JZ` on the vector's begin and 0x00759CDE `JNC`: no slots, or a slot past the end, detaches nothing.
#[test]
fn detach_rune_0x00759c60_refuses_a_slot_past_the_end() {
    let data = Tables::new();
    let mut w = World::default();
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 2));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID, rune]);
    f.item_mut(sword).unwrap().runes.clear();
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
}

/// 0x00759CE4 `CMP [..],-1 / JZ`: an empty slot detaches nothing, and the party's backpack is unchanged.
#[test]
fn detach_rune_0x00759c60_refuses_an_empty_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let party = w.party();
    let (sword, _) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let before = f.world.backpack(party).to_vec();
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
    assert_eq!(f.world.backpack(party), before);
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
}

/// `GetItemById` null (0x00759D1E `JZ`): a slot whose id is no item, gone or not an item, keeps its id.
#[test]
fn detach_rune_0x00759c60_refuses_an_id_that_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let (sword, _) = sword_with_two_slots(&mut w);
    let c = creature(&mut w);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().runes = vec![0x7FFF_0000, c];
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 1));
    assert_eq!(f.item(sword).unwrap().runes, [0x7FFF_0000, c]);
}

/// `GetParty` null (0x00759D33) or a party with no inventory (0x00759D4B): nothing is detached.
#[test]
fn detach_rune_0x00759c60_refuses_without_a_party() {
    let data = Tables::new();
    let mut w = World::default();
    let party = w.party();
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 0));
    f.world.destroy(party);
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
    assert_eq!(f.item(sword).unwrap().runes, [rune, OBJECT_INVALID]);
}

/// `AddItemTo(rune, party+0x20C)` (0x00759D85): the rune is in the party's backpack, the slot -1 (0x00759DBB), the answer 1.
#[test]
fn detach_rune_0x00759c60_puts_the_rune_in_the_partys_backpack() {
    let data = Tables::new();
    let mut w = World::default();
    let party = w.party();
    let (sword, rune) = sword_with_two_slots(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 1));
    assert!(!f.world.backpack(party).contains(&rune));
    assert!(crate::game::items::runes::detach_rune(&mut f, sword, 1));
    assert_eq!(f.item(sword).unwrap().runes, [OBJECT_INVALID; 2]);
    assert!(f.world.backpack(party).contains(&rune));
}

/// An add that fails (its result byte not 1, 0x00759D9A) leaves the slot's id, and the flags are put back all the same
/// (0x00759DF8): a recipe added to the party's Inventory is learnt and consumed, not placed.
#[test]
fn detach_rune_0x00759c60_keeps_the_slot_when_the_add_fails() {
    let data = Tables::new();
    let mut w = World::default();
    let (sword, rune) = sword_with_two_slots(&mut w);
    {
        let r = w.get_mut(rune).unwrap().item.as_mut().unwrap();
        r.base_item = crate::game::crafting::BASE_ITEM_RECIPE;
        r.props.crafting_recipe = 11;
    }
    w.get_mut(sword).unwrap().item.as_mut().unwrap().runes = vec![rune, OBJECT_INVALID];
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(!crate::game::items::runes::detach_rune(&mut f, sword, 0));
    assert_eq!(f.item(sword).unwrap().runes, [rune, OBJECT_INVALID]);
    assert_eq!(f.world.inventory_flags, 0);
}

/// RecalculateCost (0x00755430 at 0x00759DCE): the value counted again without the rune taken out.
#[test]
fn detach_rune_0x00759c60_counts_the_value_again_without_the_rune() {
    let mut data = Tables::new();
    data.ints.insert((MATERIAL_TYPES, "material".into(), 60), 5);
    data.floats.insert((MATERIAL_RULES, "costmultiplier".into(), 5), 3.0);
    let mut w = World::default();
    let (sword, rune) = sword_with_two_slots(&mut w);
    {
        let s = w.get_mut(sword).unwrap().item.as_mut().unwrap();
        s.material = 60;
        s.base_cost = 100;
    }
    w.get_mut(rune).unwrap().item.as_mut().unwrap().value = 50;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, rune, 0));
    assert_eq!(f.item(sword).unwrap().value, 350);
    assert!(crate::game::items::runes::detach_rune(&mut f, sword, 0));
    assert_eq!(f.item(sword).unwrap().value, 300);
}

/// What a creature holds in a slot of its active set.
fn held(w: &World, o: u32, slot: i32) -> Option<u32> {
    in_slot(w, o, slot, active_set(w, o))
}

/// Two party members (`set_follower_state` 1) beside the rigged creature, which is one of them.
fn two_members(data: &Tables) -> (World, u32, u32) {
    let (mut w, c) = rigged(data);
    let d = w.add(ObjectType::Creature, "d", "d", w.get(c).unwrap().area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, c, 1);
    crate::game::party::membership::set_follower_state(&mut w, d, 1);
    (w, c, d)
}

/// The inventory's close (0x007317B9-0x0073189E) goes over each member of the active party (+0x234): one whose main hand
/// is empty and whose off hand holds a weapon has it unequipped (0x0073186D) and equipped in the main hand (0x00731881).
#[test]
fn closing_the_inventory_moves_each_members_lone_off_hand_weapon_to_the_main_hand() {
    let data = Tables::new();
    let (mut w, c, d) = two_members(&data);
    let (a, b) = (made(&mut w, 2), made(&mut w, 2));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, a, SLOT_OFFHAND, -1));
    assert!(f.equip(d, b, SLOT_OFFHAND, -1));
    move_lone_off_hands(&mut f);
    for (o, item) in [(c, a), (d, b)] {
        assert_eq!(held(f.world, o, SLOT_MAIN), Some(item));
        assert_eq!(held(f.world, o, SLOT_OFFHAND), None);
    }
}

/// Only the active party is gone over: a creature outside it keeps its lone off-hand weapon.
#[test]
fn closing_the_inventory_leaves_a_creature_outside_the_party_alone() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_OFFHAND, -1));
    move_lone_off_hands(&mut f);
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(sword));
    assert_eq!(held(f.world, c, SLOT_MAIN), None);
}

/// The move is into the main hand of the active weapon set (`ItemIn` 0x007F4EA0 asks no set; `Equip(item, 0, -1)`).
#[test]
fn closing_the_inventory_moves_the_off_hand_of_the_active_set() {
    let data = Tables::new();
    let (mut w, c, _) = two_members(&data);
    let sword = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, 1);
    assert!(f.equip(c, sword, SLOT_OFFHAND, -1));
    assert_eq!(in_slot(f.world, c, SLOT_OFFHAND, 1), Some(sword));
    move_lone_off_hands(&mut f);
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 1), Some(sword));
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), None);
}

/// A shield (bitm_base `Type` 3, 0x0073185C) in the off hand stays, the main hand empty or not.
#[test]
fn closing_the_inventory_leaves_a_lone_shield_in_the_off_hand() {
    let data = Tables::new();
    let (mut w, c, _) = two_members(&data);
    let shield = made(&mut w, 6);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    move_lone_off_hands(&mut f);
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(shield));
    assert_eq!(held(f.world, c, SLOT_MAIN), None);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
}

/// A main hand that holds anything (0x00731863) leaves both hands as they are.
#[test]
fn closing_the_inventory_leaves_both_hands_where_the_main_hand_is_held() {
    let data = Tables::new();
    let (mut w, c, _) = two_members(&data);
    let (main, off) = (made(&mut w, 2), made(&mut w, 2));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, main, SLOT_MAIN, -1));
    assert!(f.equip(c, off, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    move_lone_off_hands(&mut f);
    assert_eq!(held(f.world, c, SLOT_MAIN), Some(main));
    assert_eq!(held(f.world, c, SLOT_OFFHAND), Some(off));
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 0);
}

/// The equip is the plain `CCCreature::Equip` (flags 0x52 at 0x006BC83B, not the wrappers' bypass 0x100): a weapon the
/// main hand does not take (its `EquippableSlots` the off hand's bit alone) is still unequipped, its result not looked
/// at (0x00731872), and stays in the backpack.
#[test]
fn closing_the_inventory_leaves_in_the_backpack_a_weapon_the_main_hand_refuses() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "type".into(), 200), 2);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 2);
    let (mut w, c, _) = two_members(&data);
    let dagger = made(&mut w, 200);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, dagger, SLOT_OFFHAND, -1));
    move_lone_off_hands(&mut f);
    assert_eq!(held(f.world, c, SLOT_MAIN), None);
    assert_eq!(held(f.world, c, SLOT_OFFHAND), None);
    assert!(f.world.backpack(c).contains(&dagger));
}

/// The move is an unequip and an equip, so the member is sent the item's UNEQUIP and then its EQUIP.
#[test]
fn closing_the_inventory_sends_the_moved_weapons_unequip_and_equip() {
    let data = Tables::new();
    let (mut w, c, _) = two_members(&data);
    let sword = made(&mut w, 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, sword, SLOT_OFFHAND, -1));
    f.log.clear();
    f.world.take_raised_now();
    move_lone_off_hands(&mut f);
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 1);
    assert_eq!(sent(f.world, EVENT_EQUIP, c), 1);
    let unequip = sent_at(f.world, EVENT_UNEQUIP, c);
    let equip = sent_at(f.world, EVENT_EQUIP, c);
    assert!(unequip < equip);
}

#[test]
fn an_item_added_to_the_party_is_newly_acquired_until_the_screen_clears_it() {
    // CCParty OnItemAdded 0x006313A0 sets item +0x620 unless the global flags hold 0x40; ClearNewlyAcquiredFlag
    // 0x00731B70 clears it and that of the backpack's items of the same StackingGroupID.
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let party = w.party();
    let (a, b, c) = (made(&mut w, 2), made(&mut w, 3), made(&mut w, 4));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.move_into(a, party));
    assert!(f.move_into(b, party));
    assert!(f.with_flags(NO_NEW_MARK, |f| f.move_into(c, party)));
    let mark = |f: &Functions<'_>, i| f.world.get(i).unwrap().item.as_ref().unwrap().newly_acquired;
    assert!(mark(&f, a) && mark(&f, b) && !mark(&f, c));
    // The adds gave a the group 1 and b, alike, a's (`FindLocationFor` 0x007CA5E0); b is given another to show a different group is not cleared.
    f.world.get_mut(b).unwrap().item.as_mut().unwrap().props.stacking_group = 5.0;
    crate::game::items::clear_newly_acquired(f.world, a);
    assert!(!mark(&f, a) && mark(&f, b));
}

/// A world with a creature and `n` items in the party's inventory, each marked newly acquired and in stacking group 1.
fn marked_party_items(n: usize) -> (World, u32, Vec<u32>) {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let party = w.party();
    let items: Vec<u32> = (0..n).map(|_| made(&mut w, 2)).collect();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    for &i in &items {
        assert!(f.move_into(i, party));
    }
    for &i in &items {
        let d = w.get_mut(i).unwrap().item.as_mut().unwrap();
        d.newly_acquired = true;
        d.props.stacking_group = 1.0;
    }
    (w, c, items)
}

fn marked(w: &World, i: u32) -> bool {
    w.get(i).unwrap().item.as_ref().unwrap().newly_acquired
}

fn item_data(w: &mut World, i: u32) -> &mut ItemData {
    w.get_mut(i).unwrap().item.as_mut().unwrap()
}

/// `GetItemById` (0x005D5870, 0x00731BAC): an id that is not an item's clears nothing.
#[test]
fn clearing_newly_acquired_for_no_item_clears_nothing() {
    let (mut w, c, items) = marked_party_items(2);
    clear_newly_acquired(&mut w, c);
    clear_newly_acquired(&mut w, 0x7FFF_0000);
    assert!(items.iter().all(|&i| marked(&w, i)));
}

/// The item's own flag (+0x620) is cleared wherever it is (0x00731BC3): here an item no one holds.
#[test]
fn clearing_newly_acquired_clears_the_item_wherever_it_is() {
    let (mut w, _, _) = marked_party_items(0);
    let loose = made(&mut w, 2);
    item_data(&mut w, loose).newly_acquired = true;
    clear_newly_acquired(&mut w, loose);
    assert!(!marked(&w, loose));
}

/// In the backpack's list (the party inventory's +0x8, 0x00731BF5): every backpack item of its StackingGroupID (+0x600,
/// 0x00731C4D) is cleared, one of another group is not.
#[test]
fn clearing_newly_acquired_in_the_backpack_clears_its_group_there() {
    let (mut w, _, items) = marked_party_items(3);
    item_data(&mut w, items[2]).props.stacking_group = 2.0;
    clear_newly_acquired(&mut w, items[0]);
    assert!(!marked(&w, items[0]));
    assert!(!marked(&w, items[1]));
    assert!(marked(&w, items[2]));
}

/// In the plot items' list (the party inventory's +0x18, 0x00731C9B): every plot item of its StackingGroupID (0x00731CF5)
/// is cleared (0x00731D1B), one of another group is not.
#[test]
fn clearing_newly_acquired_among_the_plot_items_clears_its_group_there() {
    let (mut w, _, items) = marked_party_items(3);
    for &i in &items {
        item_data(&mut w, i).plot = true;
    }
    item_data(&mut w, items[2]).props.stacking_group = 2.0;
    clear_newly_acquired(&mut w, items[0]);
    assert!(!marked(&w, items[0]) && !marked(&w, items[1]));
    assert!(marked(&w, items[2]));
}

/// Only the item's own list is walked (0x00731BF5, 0x00731C9D): a plot item's clear leaves the backpack's items of its group,
/// a backpack item's leaves the plot items'. The list is `Inventory::FindLocationFor`'s (0x0073F710), which tests the plot
/// flag (0x0073F714) before copper (0x0073F739): a plot item of copper's base item is among the plot items.
#[test]
fn clearing_newly_acquired_keeps_to_the_items_own_list() {
    let (mut w, _, items) = marked_party_items(5);
    item_data(&mut w, items[2]).plot = true;
    item_data(&mut w, items[3]).plot = true;
    let plot_copper = item_data(&mut w, items[4]);
    plot_copper.plot = true;
    plot_copper.base_item = loot::COPPER;
    clear_newly_acquired(&mut w, items[2]);
    assert!(!marked(&w, items[2]) && !marked(&w, items[3]));
    assert!(
        !marked(&w, items[4]),
        "a plot item of copper's base item is a plot item"
    );
    assert!(marked(&w, items[0]) && marked(&w, items[1]));
    // Marked again, the plot items stay marked for a backpack item's clear.
    for &i in &items[2..] {
        item_data(&mut w, i).newly_acquired = true;
    }
    clear_newly_acquired(&mut w, items[0]);
    assert!(!marked(&w, items[0]) && !marked(&w, items[1]));
    assert!(items[2..].iter().all(|&i| marked(&w, i)));
    // The plot item of copper's base item clears its group among the plot items.
    clear_newly_acquired(&mut w, items[4]);
    assert!(items[2..].iter().all(|&i| !marked(&w, i)));
}

/// Neither list (0x00731C9D to the end): a worn item, or copper in the money's location, clears itself alone.
#[test]
fn clearing_newly_acquired_outside_the_two_lists_clears_the_item_alone() {
    let (mut w, c, items) = marked_party_items(3);
    // Copper (the money's location, +0x28) of the same group as the backpack's items.
    item_data(&mut w, items[2]).base_item = loot::COPPER;
    clear_newly_acquired(&mut w, items[2]);
    assert!(!marked(&w, items[2]));
    assert!(marked(&w, items[0]) && marked(&w, items[1]));
    // A worn item of the same group.
    let sword = made(&mut w, 2);
    {
        let data = Tables::new();
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
    }
    let d = item_data(&mut w, sword);
    d.newly_acquired = true;
    d.props.stacking_group = 1.0;
    clear_newly_acquired(&mut w, sword);
    assert!(!marked(&w, sword));
    assert!(marked(&w, items[0]) && marked(&w, items[1]));
}

/// `CCItem::LoadFromStruct` (0x00758340) reads BaseCost (0x3FD) only where the save has the field, and then whatever it holds,
/// 0 too: a saved zero overrides the template's cost, an absent field leaves it.
#[test]
fn a_saved_zero_base_cost_overrides_the_template_and_an_absent_one_does_not() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let mut base = |saved: SavedItem| {
        let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
        f.world.get(id).unwrap().item.as_ref().unwrap().base_cost
    };
    let plain = SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..SavedItem::default()
    };
    let template = base(plain.clone());
    let zero = base(SavedItem {
        base_cost: Some(0),
        ..plain.clone()
    });
    let seven = base(SavedItem {
        base_cost: Some(7),
        ..plain
    });
    assert_eq!((zero, seven), (0, 7));
    assert_eq!(template, data.item_template("sword").map_or(0, |t| t.cost));
}

/// `CCCreature::Equip` (0x006BC7F0), the ammunition's first step: with no main hand item nothing is unequipped, so arrows put
/// on beside a shield leave the shield.
#[test]
fn ammunition_equipped_into_an_empty_main_hand_keeps_the_shield() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (shield, arrows) = (made(&mut w, 6), made(&mut w, 27));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, -1));
    assert_eq!(in_slot(f.world, c, SLOT_OFFHAND, 0), Some(shield));
    assert_eq!(in_slot(f.world, c, SLOT_RANGEDAMMO, 0), Some(arrows));
}

/// The same step: ammunition the main hand's launcher does not shoot (its bitm_base `Ammo`) takes the hands off, and the
/// made ammunition the launcher had is destroyed first (0x006A5CD0); the ammunition it does shoot leaves the hand be.
#[test]
fn ammunition_the_main_hand_does_not_shoot_clears_the_hands() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (crossbow, arrows, bolts) = (made(&mut w, 20), made(&mut w, 27), made(&mut w, 28));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, crossbow, SLOT_MAIN, -1));
    let made_bolts = in_slot(f.world, c, SLOT_RANGEDAMMO, 0).expect("bolts made for the crossbow");
    assert!(f.equip(c, bolts, SLOT_RANGEDAMMO, -1));
    assert!(
        f.world.get(made_bolts).is_none(),
        "the made ammunition is destroyed first"
    );
    assert_eq!(
        in_slot(f.world, c, SLOT_MAIN, 0),
        Some(crossbow),
        "bolts are what it shoots"
    );
    assert!(f.equip(c, arrows, SLOT_RANGEDAMMO, -1));
    assert_eq!(in_slot(f.world, c, SLOT_MAIN, 0), None, "arrows are not");
}

/// An item's effects are the wearer's only in the active weapon set (`OnItemEquipped` 0x006C16E0 sets the item's wearer for
/// that set alone), so a rune put in one stowed in the other set changes no effects.
#[test]
fn only_an_item_of_the_active_set_has_a_wearer() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let (active, stowed) = (made(&mut w, 2), made(&mut w, 2));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, active, SLOT_MAIN, 0));
    assert!(f.equip(c, stowed, SLOT_MAIN, 1));
    assert_eq!(f.wearer(active), Some(c));
    assert_eq!(f.wearer(stowed), None);
}

/// `Equipment::FindLocationFor` (0x00797EC0): an item that chooses its slot takes the first slot it fits that is empty or
/// holds a removable item; an irremovable item in a slot is passed over, and an irremovable two-hander in the main hand
/// shuts the off hand too; no fitting slot, no equip.
#[test]
fn an_item_choosing_its_slot_takes_the_first_fitting_one_and_passes_irremovables() {
    let mut data = Tables::new();
    // 300 fits the main hand or the off hand; 301 is a two-hander (main hand only).
    data.ints.insert((BITM_BASE, "equippableslots".into(), 300), 3);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 301), 1);
    let (mut w, c) = rigged(&data);
    let (a, b, two) = (made(&mut w, 300), made(&mut w, 300), made(&mut w, 301));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, a), Some((SLOT_MAIN, 0)));
    assert!(f.equip(c, a, SLOT_INVALID, -1));
    // The main hand holds a removable item: it is still the first slot that fits.
    assert_eq!(f.find_location_for(c, b), Some((SLOT_MAIN, 0)));
    f.item_mut(a).unwrap().irremovable = true;
    assert_eq!(f.find_location_for(c, b), Some((SLOT_OFFHAND, 0)));
    assert!(f.equip(c, b, SLOT_INVALID, -1));
    assert_eq!(f.find_location_for(c, two), None, "the main hand is irremovable");
}

/// `Equipment::FindLocationFor` (0x00797EC0): the record it answers carries the equipment's active set (0x00797F2B), so an
/// item that chooses its slot while another set is asked for goes into the active set.
#[test]
fn find_location_for_0x00797ec0_answers_the_active_set() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "equippableslots".into(), 300), 3);
    let (mut w, c) = rigged(&data);
    let a = made(&mut w, 300);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, a, SLOT_INVALID, 1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&a));
    assert!(f.world.get(c).unwrap().weapon_sets.is_empty());
}

/// Tables for `FindLocationFor` (0x00797EC0): `slot_tables`' base items, with 300 fitting the main hand, the off hand
/// and RANGEDAMMO (EquippableSlots 7), and 301 the off hand and RANGEDAMMO (6).
fn location_tables() -> Tables {
    let mut data = slot_tables(None);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 300), 7);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 301), 6);
    data
}

/// `Equipment::FindLocationFor` (0x00797EC0): slots are tried from 0 up (ESI from 0, 0x00797ECB); a one-hander with both
/// hands free takes the main hand.
#[test]
fn find_location_for_0x00797ec0_the_first_fitting_slot_is_chosen() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let light = made(&mut w, LIGHT_BASE);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, light), Some((SLOT_MAIN, 0)));
}

/// `Equipment::FindLocationFor` (0x00797EC0): an occupied slot whose item is removable (+0x630 clear, `JZ` at 0x00797EF1)
/// is asked like an empty one, so it is chosen; the move then puts the old item into the pack.
#[test]
fn find_location_for_0x00797ec0_a_removable_occupant_does_not_block_its_slot() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let old = made(&mut w, LIGHT_BASE);
    let new = made(&mut w, LIGHT_BASE);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.equip(c, old, SLOT_MAIN, -1));
    assert_eq!(f.find_location_for(c, new), Some((SLOT_MAIN, 0)));
    assert!(f.equip(c, new, SLOT_INVALID, -1));
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&new));
    assert!(f.world.backpack(c).contains(&old));
}

/// `Equipment::FindLocationFor` (0x00797EC0): a slot holding an irremovable item is passed over (`ADD ESI, 1` at
/// 0x00797F23): an item for the off hand or RANGEDAMMO, its off hand held fast, goes to RANGEDAMMO.
#[test]
fn find_location_for_0x00797ec0_an_irremovable_occupant_is_passed_over() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let item = made(&mut w, 301);
    irremovable_in(&mut w, c, SLOT_OFFHAND);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, item), Some((SLOT_RANGEDAMMO, 0)));
}

/// `Equipment::FindLocationFor` (0x00797EC0): an irremovable two-hander in the main hand (`IsTwoHanded` 0x00A664C0 at
/// 0x00797EFD) sends the search on to slot 2 (`MOV ESI, 1; ADD ESI, ESI`, 0x00797F06): the empty off hand is not tried.
#[test]
fn find_location_for_0x00797ec0_an_irremovable_two_hander_shuts_the_off_hand() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let great = made(&mut w, TWO_HANDED_BASE);
    w.get_mut(great).unwrap().item.as_mut().unwrap().irremovable = true;
    w.get_mut(c).unwrap().equipped.insert(SLOT_MAIN, great);
    let item = made(&mut w, 300);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, item), Some((SLOT_RANGEDAMMO, 0)));
}

/// `Equipment::FindLocationFor` (0x00797EC0): an irremovable one-hander in the main hand (`IsTwoHanded` false, `JZ` at
/// 0x00797F04) skips the main hand alone: the off hand is tried next and taken.
#[test]
fn find_location_for_0x00797ec0_an_irremovable_one_hander_skips_only_the_main_hand() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    irremovable_in(&mut w, c, SLOT_MAIN);
    let item = made(&mut w, 300);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, item), Some((SLOT_OFFHAND, 0)));
}

/// `Equipment::FindLocationFor` (0x00797EC0): a free slot is taken only where `CanEquipItemInSlot` (0x006AF630, CALL at
/// 0x00797F1A) answers OK. An item the creature cannot use (damaged, `EQUIP_UNUSABLE`) finds no slot (255 and set -1,
/// 0x00797F3B), and an equip that lets it choose is refused.
#[test]
fn find_location_for_0x00797ec0_a_slot_must_answer_ok() {
    use crate::game::items::equipment::EQUIP_UNUSABLE;
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let broken = made(&mut w, LIGHT_BASE);
    mark_damaged(&mut w, broken);
    assert_eq!(slot_reason(&mut w, &data, c, broken, SLOT_MAIN), EQUIP_UNUSABLE);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, broken), None);
    assert!(!f.equip(c, broken, SLOT_INVALID, -1));
    assert!(f.world.get(c).unwrap().equipped.is_empty());
}

/// `Equipment::FindLocationFor` (0x00797EC0): what a slot holds is read of the live slots, the active set's
/// (`SlotItemLocation::ItemIn` 0x007F4EA0): an irremovable item in a stowed set's main hand does not block it.
#[test]
fn find_location_for_0x00797ec0_a_stowed_sets_item_does_not_block_a_slot() {
    let data = location_tables();
    let (mut w, c) = rigged(&data);
    let stowed = made(&mut w, LIGHT_BASE);
    w.get_mut(stowed).unwrap().item.as_mut().unwrap().irremovable = true;
    w.get_mut(c).unwrap().weapon_sets.insert((1, SLOT_MAIN), stowed);
    let item = made(&mut w, LIGHT_BASE);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(f.find_location_for(c, item), Some((SLOT_MAIN, 0)));
}

/// `CCCreature::OnItemRemoved` (0x006A2FA0): the holder's override of the base call that raises INVENTORY_REMOVED sets the
/// item flag "no inventory events" for a creature that is not in the party, so an item leaving a stranger's pack tells nobody.
#[test]
fn an_item_leaving_a_creature_outside_the_party_raises_no_removed_event() {
    let data = Tables::new();
    let (mut w, stranger) = rigged(&data);
    let item = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(stranger, item);
        f.take_item(item);
    }
    let told = w
        .take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_INVENTORY_REMOVED)
        .count();
    assert_eq!(told, 0);
}

/// The INVENTORY_REMOVED events waiting that name `item`.
fn removed_events_of(w: &mut World, item: u32) -> usize {
    w.take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_INVENTORY_REMOVED && e.objects.first() == Some(&item))
        .count()
}

/// `ForScript_RemoveItem` (0x00762100): an id that is no item (GetItemById null, the JZ at 0x00762161) leaves the default
/// ItemMove, nothing taken from anyone and no event.
#[test]
fn for_script_remove_item_0x00762100_takes_nothing_for_no_item() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let c = w.hero();
    let kept = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, kept);
    }
    w.take_due_events_for_test();
    let before = w.get(w.pack_of(c)).unwrap().inventory.clone();
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(f.take_item(OBJECT_INVALID), OBJECT_INVALID);
        assert_eq!(f.remove_item(OBJECT_INVALID, -1), 0);
    }
    assert_eq!(w.get(w.pack_of(c)).unwrap().inventory, before);
    assert!(w.take_due_for_test().is_empty());
}

/// `ForScript_RemoveItem` (0x00762100): an item with no location (+0x4E8 null) is a success (the byte set at 0x007621B6)
/// with nothing done: no Remove is called, so no event, and the item is left as it was, existing and held by no one.
#[test]
fn for_script_remove_item_0x00762100_an_item_with_no_holder_is_left_as_it_is() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let item = made(&mut w, 2);
    w.take_due_events_for_test();
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(f.take_item(item), OBJECT_INVALID);
        assert_eq!(f.item(item).unwrap().owner, OBJECT_INVALID);
    }
    assert!(w.get(item).is_some());
    assert_eq!(removed_events_of(&mut w, item), 0);
}

/// `ForScript_RemoveItem` (0x00762100): a held item goes through its location's Remove (the call at 0x0076218F, after
/// `CanRemoveChecked` 0x007611E0 lets any item through): out of the backpack, INVENTORY_REMOVED to the party member that
/// held it, the item left with no holder; the holder is answered.
#[test]
fn for_script_remove_item_0x00762100_takes_a_held_item_from_its_backpack_and_tells_the_holder() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    // The hero, in the party: a creature outside it is told nothing (`CCCreature::OnItemRemoved` 0x006A2FA0).
    let c = w.hero();
    let item = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
    }
    w.take_due_events_for_test();
    let holder = {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.take_item(item)
    };
    assert_ne!(holder, OBJECT_INVALID);
    assert!(!w.get(w.pack_of(c)).unwrap().inventory.contains(&item));
    assert_eq!(w.get(item).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
    // The holder's Remove tells its owner: for the party's shared pack that is the controlled creature alone
    // (`OnItemRemoved` 0x00631470, the party no object a script runs on, 0x00763145).
    let want = [crate::game::party::selection::controlled(&w)];
    let told: Vec<u32> = w
        .take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_INVENTORY_REMOVED && e.objects.first() == Some(&item))
        .map(|(to, _)| to)
        .collect();
    assert!(!told.is_empty());
    assert_eq!(told, want);
}

/// `ForScript_RemoveItem` (0x00762100): a worn item's location is the equipment, whose Remove takes it out of its slot
/// (the UNEQUIP), and the item is left with no holder.
#[test]
fn for_script_remove_item_0x00762100_takes_a_worn_item_out_of_its_slot() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let sword = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
    }
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
    let holder = {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.take_item(sword)
    };
    assert_eq!(holder, c);
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), None);
    assert!(!w.get(c).unwrap().inventory.contains(&sword));
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
}

/// `ForScript_RemoveItem` (0x00762100): the count goes unchanged to the holder's Remove (0x00762186), which splits off a
/// copy for 0 < n < the stack (`Backpack::Remove` 0x007619E0 -> 0x00759740): the original keeps the rest and stays held.
/// Any other count (-1, 0, the stack, more) takes the whole item.
#[test]
fn for_script_remove_item_0x00762100_passes_the_count_to_the_holders_remove() {
    let data = Tables::new();
    for (n, left) in [(3, Some(7)), (-1, None), (0, None), (10, None), (11, None)] {
        let (mut w, _) = rigged(&data);
        let c = w.hero();
        let item = made(&mut w, 2);
        w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 10;
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
        let removed = f.remove_item(item, n);
        match left {
            Some(rest) => {
                assert_eq!(removed, n, "count {n}");
                assert_eq!(f.item(item).unwrap().stack, rest, "count {n}");
                let pack = f.world.pack_of(c);
                assert!(f.world.get(pack).unwrap().inventory.contains(&item), "count {n}");
            }
            None => {
                assert_eq!(removed, 10, "count {n}");
                assert!(f.world.get(item).is_none(), "count {n}");
            }
        }
    }
}

/// `ForScript_RemoveItem` (0x00762100) destroys nothing (no destroy between 0x00762100 and 0x007621D1): a held item taken
/// still exists, for its caller to place or destroy.
#[test]
fn for_script_remove_item_0x00762100_leaves_the_taken_item_existing() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let c = w.hero();
    let item = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
        f.take_item(item);
    }
    assert!(w.get(item).is_some_and(|o| o.item.is_some()));
}

/// `CCItem::EventHandler` (0x00753B10): a held item destroyed by the engine's destroy event leaves its holder with the events
/// of a removal first (INVENTORY_REMOVED to the holder), and the event 0x10 uses up one of a stack, the last destroying it.
#[test]
fn a_destroyed_held_item_is_removed_first_and_consume_takes_one_then_the_item() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    // The hero, who is in the party: a creature outside it is told nothing of a removal (`CCCreature::OnItemRemoved` 0x006A2FA0).
    let c = w.hero();
    let item = made(&mut w, 2);
    let second = made(&mut w, 2);
    w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 2;
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
        f.put_in(c, second);
        f.consume_one(item);
        assert_eq!(f.item(item).unwrap().stack, 1);
        f.consume_one(item);
        // Slot 0x198 with 0 (CALL EDX at 0x00753B6C, `CCItem::ForScript_DestroyObject` 0x00752C90): its destroy asked.
        assert!(
            f.world.get(item).unwrap().destroy_pending,
            "the last one asks the item's destroy"
        );
        f.world.destroy_due();
        assert!(f.world.get(item).is_none(), "its event 0xB destroys the item");
    }
    w.take_due_events_for_test();
    crate::world::destroy::queue(&mut w, second, 0.0);
    w.destroy_due();
    assert!(w.get(second).is_none());
    let removed = w
        .take_due_for_test()
        .into_iter()
        .filter(|(to, e)| *to == c && e.kind == EVENT_INVENTORY_REMOVED)
        .count();
    assert_eq!(removed, 1, "the holder is told of the removal before the item goes");
}

#[test]
fn a_followers_stored_equipment_goes_back_to_its_slot_and_is_then_forgotten() {
    // StoreFollowerInventory (0x00638EB0) notes each item in the party's map (+0x434, saved as 16288) with its owner, slot and
    // set; RestoreFollowerInventory (0x00639290) puts it back there, and its move out of the chest makes the party forget it
    // (`CCPlaceable::OnItemRemoved` 0x0074FC60 -> `ForgetStoredItem` 0x00636250): the map holds only what is still stored.
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let sword = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, sword, SLOT_MAIN, -1));
    }
    call(
        &mut w,
        &data,
        c,
        STORE_FOLLOWER_INVENTORY,
        &[Value::Object(c), Value::Object(chest)],
    );
    assert!(w.get(chest).unwrap().inventory.contains(&sword));
    assert_eq!(w.party_state.stored_items.get(&sword).map(|s| s.owner), Some(c));
    call(
        &mut w,
        &data,
        c,
        RESTORE_FOLLOWER_INVENTORY,
        &[Value::Object(c), Value::Object(chest)],
    );
    assert_eq!(w.get(c).unwrap().equipped.get(&SLOT_MAIN), Some(&sword));
    assert!(w.party_state.stored_items.is_empty());
}

/// A rune's passive properties on a worn item are created by the OUTER item, not the rune (`CCItem::ApplyProperties`
/// 0x00759A40 passes the outer item down, `RemoveCreatedEffects` 0x00757B90 matches creator == the outer item for every
/// rune): so taking the outer item off, or a rune out, removes exactly the effects the outer item's tree created.
#[test]
fn a_runes_effects_belong_to_the_item_it_is_in() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World, who| {
        let item = call(
            w,
            &data,
            who,
            CREATE_ITEM_ON_OBJECT,
            &[r("wise_robe.uti"), O(who), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = item[..] else { panic!("{item:?}") };
        item
    };
    let robe = make(&mut w, c);
    let rune = make(&mut w, c);
    w.get_mut(robe).unwrap().item.as_mut().unwrap().runes = vec![OBJECT_INVALID];
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(robe), I(4), I(-1)]);
    assert_eq!(willpower_effects(&w, c).len(), 1, "the robe's own");
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::items::runes::attach_rune(&mut f, robe, rune, 0));
    let created: Vec<u32> = f
        .world
        .get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.kind == 1012 && !e.invalid)
        .map(|e| e.creator)
        .collect();
    assert_eq!(created, [robe, robe], "the rune's effect is the robe's creation");
    // Out again: the rune's effect goes with the rest, the robe's own put on again.
    assert!(crate::game::items::runes::detach_rune(&mut f, robe, 0));
    assert_eq!(willpower_effects(f.world, c).len(), 1);
    // The wearer's effects of the outer item all come off with it, a rune's included.
    assert!(crate::game::items::runes::attach_rune(&mut f, robe, rune, 0));
    call(f.world, &data, c, UNEQUIP_ITEM, &[O(c), O(robe)]);
    assert!(willpower_effects(f.world, c).is_empty());
}

/// AddItemProperty on an item nobody wears only stores the property (`ADDITEMPROPERTY` 0x00665290 calls
/// `ForScript_AddItemProperty` 0x006AC9A0 only for an item with a wearer); it takes effect when the item is put on.
#[test]
fn a_property_added_to_an_unworn_item_is_stored_and_applied_when_worn() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let robe = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("wise_robe.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(robe)] = robe[..] else { panic!("{robe:?}") };
    call(&mut w, &data, c, REMOVE_ITEM_PROPERTY, &[O(robe), I(1002)]);
    call(&mut w, &data, c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(5)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_PROPERTY_POWER, &[O(robe), I(1002), I(0)]),
        [I(5)]
    );
    assert!(willpower_effects(&w, c).is_empty());
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(robe), I(255), I(-1)]);
    assert_eq!(willpower_effects(&w, c), [(4, vec![3, 0], vec![5.0, 0.0])]);
}

/// The interface clicks when an item goes on or off (`EquipItemMessage` 0x006BE330, `UnequipItemMessage` 0x006BC050): each
/// kind of item has its own row, the unequip's never the equip's, the equip sounds only where the item went on, the unequip
/// sounds whatever comes of it, and the equip goes on as the player's (the EQUIP event's second int is 1).
#[test]
fn the_equip_and_unequip_clicks_follow_the_item_type_and_the_result() {
    for kind in [0, 2, 3, 4, 5, 6, 8] {
        for variation in [0, 1] {
            assert_ne!(
                equip_sound_row(kind, variation),
                unequip_sound_row(kind, variation),
                "type {kind}"
            );
        }
    }
    // A bow (type 2) and a chest piece's variations pick between two rows.
    assert_ne!(equip_sound_row(2, 0), equip_sound_row(2, 1));
    assert_ne!(equip_sound_row(4, 0), equip_sound_row(4, 1));

    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "type".into(), 200), 3);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 2);
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, 200);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let on = equip_item_gui(&mut f, c, shield, SLOT_OFFHAND);
    assert!(on.done);
    assert_eq!(on.sound_row, Some(equip_sound_row(3, 0)));
    // An item that does not go on makes no sound.
    let refused = equip_item_gui(&mut f, c, shield, 4);
    assert_eq!(refused.sound_row, None);
    let off = unequip_item_gui(&mut f, c, shield);
    assert!(off.done && !off.flash_full);
    assert_eq!(off.sound_row, Some(unequip_sound_row(3, 0)));
    // A backpack that is full refuses it (`CanAddChecked` 0x007611A0 in 0x00762990): the unequip fails, still clicks, and
    // the inventory flashes its full overlay.
    assert!(equip_item_gui(&mut f, c, shield, SLOT_OFFHAND).done);
    let full = f.world.backpack_entries(c) as i32;
    f.world
        .get_mut(c)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, full);
    let again = unequip_item_gui(&mut f, c, shield);
    assert!(!again.done && again.flash_full && again.sound_row.is_some());
}

/// Tables where base item 200 is a shield (`Type` 3) that goes in the off hand, a creature, and the shield worn there.
fn worn_shield() -> (Tables, World, u32, u32) {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "type".into(), 200), 3);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 2);
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, 200);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(c, shield, SLOT_OFFHAND, -1));
    }
    (data, w, c, shield)
}

/// `EquipItemMessage` (0x006BE330) equips through `CCCreature::Equip(item, slot, -1)` (0x006BE3F0): the slot the message
/// gives, in the active weapon set, set 1 here, not set 0's storage.
#[test]
fn equip_item_message_0x006be330_equips_in_the_slot_given_in_the_active_set() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "type".into(), 200), 3);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 2);
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, 200);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.switch_weapon_set(c, 1);
    assert!(equip_item_gui(&mut f, c, shield, SLOT_OFFHAND).done);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), Some(&shield));
    assert!(
        f.world.get(c).unwrap().weapon_sets.values().all(|&i| i != shield),
        "not a stowed set's"
    );
}

/// The click's `sound_gui` row (0x006BE378-0x006BE3CF) by the base item's `Type` (item +0x6E0) and its `SoundVariation`
/// (`CCItem::GetSoundVariation` 0x00753170), through the jump table at 0x006BE45C (Types 1 to 8) and its default 0xE.
#[test]
fn equip_item_message_0x006be330_clicks_the_row_of_the_items_type_and_variation() {
    let cases = [
        // (Type, SoundVariation, row)
        (2, 0, 0x13),
        (2, 1, 0x15),
        (3, 0, 0x17),
        (3, 1, 0x17),
        (4, 0, 0x19),
        (4, 1, 0x17),
        (5, 0, 0x15),
        (6, 0, 0x1B),
        (8, 0, 0x4E),
        (1, 0, 0xE),
        (7, 0, 0xE),
        (9, 0, 0xE),
        (0, 1, 0xE),
    ];
    for (kind, variation, row) in cases {
        assert_eq!(
            equip_sound_row(kind, variation),
            row,
            "type {kind} variation {variation}"
        );
        let mut data = Tables::new();
        data.ints.insert((BITM_BASE, "type".into(), 300), kind);
        data.ints.insert((BITM_BASE, "soundvariation".into(), 300), variation);
        // The chest slot, which no step of the equip's ammunition or melee rules touches.
        data.ints
            .insert((BITM_BASE, "equippableslots".into(), 300), 1 << SLOT_CHEST);
        let (mut w, c) = rigged(&data);
        let item = made(&mut w, 300);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        let on = equip_item_gui(&mut f, c, item, SLOT_CHEST);
        assert!(on.done, "type {kind} variation {variation}");
        assert_eq!(on.sound_row, Some(row), "type {kind} variation {variation}");
    }
}

/// 0x006BE405: an equip that is refused plays no click; the item is not worn.
#[test]
fn equip_item_message_0x006be330_refused_plays_nothing() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "type".into(), 200), 3);
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 2);
    let (mut w, c) = rigged(&data);
    let shield = made(&mut w, 200);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let refused = equip_item_gui(&mut f, c, shield, SLOT_MAIN);
    assert!(!refused.done);
    assert_eq!(refused.sound_row, None);
    assert!(f.world.get(c).unwrap().equipped.values().all(|&i| i != shield));
}

/// `GetItemById` (0x005D5870) finds items alone: an id with no object, or the creature's own (an object, not an item), ends
/// the handler (0x006BE370) with nothing equipped and no click.
#[test]
fn equip_item_message_0x006be330_for_no_item_does_nothing() {
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(
        equip_item_gui(&mut f, c, 0x7FFF_0000, SLOT_MAIN),
        GuiItemMove::default()
    );
    assert_eq!(equip_item_gui(&mut f, c, c, SLOT_MAIN), GuiItemMove::default());
    assert!(f.world.get(c).unwrap().equipped.is_empty());
}

/// Fills a creature's backpack to its limit, so an unequip has nowhere to put the item.
fn fill_backpack(w: &mut World, c: u32) {
    let full = w.backpack_entries(c) as i32;
    w.get_mut(c)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, full);
}

/// `GetItemById` (0x005D5870, at 0x006BC09D) finds items alone: an id with no object, or one of an object that is not an
/// item, ends the handler (0x006BC0A6) with nothing unequipped, no click and no flash.
#[test]
fn an_unequip_message_for_no_item_does_nothing() {
    let (data, mut w, c, shield) = worn_shield();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    assert_eq!(unequip_item_gui(&mut f, c, 0x7FFF_0000), GuiItemMove::default());
    // The creature itself is an object, but not an item.
    assert_eq!(unequip_item_gui(&mut f, c, c), GuiItemMove::default());
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), Some(&shield));
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 0);
}

/// The click (0x006BC10A-0x006BC130) plays before the unequip (0x006BC153), whatever comes of it: a refused unequip
/// clicks the same row as one that is done.
#[test]
fn an_unequip_message_clicks_whatever_comes_of_the_unequip() {
    let (data, mut w, c, shield) = worn_shield();
    fill_backpack(&mut w, c);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let refused = unequip_item_gui(&mut f, c, shield);
    assert!(!refused.done);
    assert_eq!(refused.sound_row, Some(0x18));
}

/// The click's `sound_gui` row by the base item's `Type` (item +0x6E0, 0x006BC0B7) and its `SoundVariation` (bitm_base
/// column 0xEC2488DC, 0x006BC0AE), through the jump table at 0x006BC264 (Types 1 to 8) and its default 0x11 (0x006BC105).
#[test]
fn an_unequip_message_clicks_the_row_of_the_items_type_and_variation() {
    let cases = [
        // (Type, SoundVariation, row)
        (2, 0, 0x14),
        (2, 1, 0x16),
        (3, 0, 0x18),
        (3, 1, 0x18),
        (4, 0, 0x1A),
        (4, 1, 0x18),
        (5, 0, 0x16),
        (6, 0, 0x1C),
        (8, 0, 0x4F),
        (1, 0, 0x11),
        (7, 0, 0x11),
        (9, 0, 0x11),
        (0, 1, 0x11),
    ];
    for (kind, variation, row) in cases {
        assert_eq!(
            unequip_sound_row(kind, variation),
            row,
            "type {kind} variation {variation}"
        );
        let mut data = Tables::new();
        data.ints.insert((BITM_BASE, "type".into(), 300), kind);
        data.ints.insert((BITM_BASE, "soundvariation".into(), 300), variation);
        let (mut w, c) = rigged(&data);
        let item = made(&mut w, 300);
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(
            unequip_item_gui(&mut f, c, item).sound_row,
            Some(row),
            "type {kind} variation {variation}"
        );
    }
    // An item whose base item has no row clicks the default.
    let data = Tables::new();
    let (mut w, c) = rigged(&data);
    let item = made(&mut w, 300);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert_eq!(unequip_item_gui(&mut f, c, item).sound_row, Some(0x11));
}

/// The unequip is `CCCreature::Unequip` (0x006BC153): the worn item goes into the creature's backpack, out of its slot, and
/// its UNEQUIP reaches the creature.
#[test]
fn an_unequip_message_puts_the_item_in_the_backpack_with_its_unequip_event() {
    let (data, mut w, c, shield) = worn_shield();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.log.clear();
    f.world.take_raised_now();
    assert!(unequip_item_gui(&mut f, c, shield).done);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), None);
    assert!(f.world.backpack(c).contains(&shield));
    assert_eq!(sent(f.world, EVENT_UNEQUIP, c), 1);
}

/// An unequip that is not done (the move's first byte 0, 0x006BC158) flashes `Inventory.FlashFullOverlay`
/// (0x006BC171-0x006BC1D3); the item stays where it was.
#[test]
fn a_refused_unequip_message_flashes_the_full_overlay() {
    let (data, mut w, c, shield) = worn_shield();
    fill_backpack(&mut w, c);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let refused = unequip_item_gui(&mut f, c, shield);
    assert!(!refused.done && refused.flash_full);
    assert_eq!(f.world.get(c).unwrap().equipped.get(&SLOT_OFFHAND), Some(&shield));
}

/// An unequip that is done jumps past the flash (0x006BC16B).
#[test]
fn a_done_unequip_message_does_not_flash() {
    let (data, mut w, c, shield) = worn_shield();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let off = unequip_item_gui(&mut f, c, shield);
    assert!(off.done && !off.flash_full);
}

/// Made ammunition's unequip is done whatever the backpack holds (`Unequip` writes 1 at 0x006B7747 after
/// `DestroyMadeAmmo`): it clicks and does not flash.
#[test]
fn an_unequip_message_for_made_ammunition_is_done_and_does_not_flash() {
    let (data, mut w, c, shield) = worn_shield();
    w.get_mut(shield).unwrap().item.as_mut().unwrap().made = true;
    fill_backpack(&mut w, c);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let off = unequip_item_gui(&mut f, c, shield);
    assert!(off.done && !off.flash_full);
    assert_eq!(off.sound_row, Some(0x18));
}

/// `RepairItemMessage`'s handler (0x00752CD0) mends the item and clicks row 0x4D.
#[test]
fn a_repair_message_mends_the_item_and_clicks() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let sword = made(&mut w, 2);
    w.get_mut(sword).unwrap().item.as_mut().unwrap().damaged = true;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let r = repair_item_gui(&mut f, sword);
    assert_eq!(r.sound_row, Some(REPAIR_SOUND_ROW));
    assert!(!f.world.get(sword).unwrap().item.as_ref().unwrap().damaged);
}

/// `RestoreState` (0x006A8AC0) makes everything the player's character carries or wears droppable, and no other creature's.
#[test]
fn a_restored_player_character_has_every_item_droppable_and_others_do_not() {
    let data = Tables::new();
    let (mut w, other) = rigged(&data);
    let hero = w.hero();
    let (worn, packed, theirs) = (made(&mut w, 2), made(&mut w, 2), made(&mut w, 2));
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert!(f.equip(hero, worn, SLOT_MAIN, -1));
        f.put_in(hero, packed);
        f.put_in(other, theirs);
    }
    crate::world::creature::restore_state::restore_state(&mut w, hero);
    crate::world::creature::restore_state::restore_state(&mut w, other);
    let droppable = |w: &World, i: u32| w.get(i).unwrap().item.as_ref().unwrap().droppable;
    assert!(droppable(&w, worn) && droppable(&w, packed));
    assert!(!droppable(&w, theirs));
}

/// A saved item's property lists go back through `AddProperty` (0x00756800) as the loader 0x00758340 does: an id the item
/// has is refused, the visual of each stays with its property, the shown on-hit property is restored; lists a save has empty
/// leave the template's.
#[test]
fn a_saved_items_property_lists_and_visuals_are_restored_together() {
    let mut data = Tables::new();
    data.items.insert(
        "ring".into(),
        ItemTemplate {
            properties: vec![(1002, 2)],
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "ring".into(),
        stack: 1,
        props: ItemProps {
            properties: vec![10, 11, 10],
            powers: vec![1, 2, 3],
            property_effects: vec![5, 6, 7],
            ..ItemProps::default()
        },
        property_vfx: vec![50, 60, 70],
        current_vfx: Some(11),
        current_vfx_power: Some(2),
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    let i = f.world.get(id).unwrap().item.as_ref().unwrap();
    assert_eq!(i.props.properties, [10, 11]);
    assert_eq!(i.props.property_effects, [5, 6]);
    assert_eq!(i.property_vfx.effects, [50, 60]);
    assert_eq!((i.property_vfx.current, i.property_vfx.power), (11, 2));
    let bare = SavedItem {
        resref: "ring".into(),
        stack: 1,
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &bare, Holding::Pack).unwrap();
    assert_eq!(f.world.get(id).unwrap().item.as_ref().unwrap().props.properties, [1002]);
}

/// `ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0: a call of two arguments leaves the count at -1, all (`CMP argc,3 / JL` at
/// 0x00666161), and the tag matches exactly, `std::operator==` in `ItemLocation::RemoveByTag` 0x00761B30.
#[test]
fn script_command_removeitemsbytag_0x006660c0_defaults_the_count_and_matches_the_tag_exactly() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s("Foo"), I(0), I(1)],
        );
        let [O(item)] = v[..] else { panic!() };
        item
    };
    let (a, b) = (make(&mut w), make(&mut w));
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("foo")]);
    assert!(
        w.get(a).is_some() && w.get(b).is_some(),
        "a tag of another case matches nothing"
    );
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("Foo")]);
    assert!(gone(&w, a) && gone(&w, b), "no count removes all");
}

/// A sword tagged `tag` made in `c`'s pack by CreateItemsOnObject.
fn sword_tagged(w: &mut World, data: &Tables, c: u32, tag: &str) -> u32 {
    let v = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(tag), I(0), I(1)],
    );
    let [O(item)] = v[..] else { panic!() };
    item
}

/// `ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0: a third argument is popped as the count (StackPopInteger at 0x0066616E)
/// and handed to the take (0x00666194): two of three matching items go, the third stays held.
#[test]
fn script_command_removeitemsbytag_0x006660c0_takes_no_more_than_the_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let items = [0; 3].map(|_| sword_tagged(&mut w, &data, c, "x"));
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(2)]);
    let left: Vec<u32> = items.into_iter().filter(|&i| !gone(&w, i)).collect();
    assert_eq!(left.len(), 1, "two taken, one left");
    assert!(
        w.get(c).unwrap().inventory.contains(&left[0]),
        "the one left still held"
    );
}

/// `ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0: only the take's matches are destroyed (0x006661AF); an item of another
/// tag stays held.
#[test]
fn script_command_removeitemsbytag_0x006660c0_leaves_items_of_another_tag() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let hit = sword_tagged(&mut w, &data, c, "x");
    let other = sword_tagged(&mut w, &data, c, "y");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x")]);
    assert!(gone(&w, hit));
    assert!(w.get(c).unwrap().inventory.contains(&other), "another tag stays held");
}

/// `ScriptCommand::REMOVEITEMSBYTAG` 0x006660C0: an object that is no item possessor (`GetItemPossessorById` 0x005D5C20
/// null, the JZ at 0x00666189) removes nothing, here an area, an item and OBJECT_INVALID; nothing is pushed either way
/// (the handler returns 0 at 0x006661D9 with no push).
#[test]
fn script_command_removeitemsbytag_0x006660c0_removes_nothing_for_a_non_possessor_and_pushes_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = sword_tagged(&mut w, &data, c, "x");
    let area = w.get(c).unwrap().area;
    for o in [area, item, OBJECT_INVALID] {
        let pushed = call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(o), s("x"), I(-1)]);
        assert!(pushed.is_empty(), "nothing pushed");
        assert!(w.get(item).is_some(), "the creature's item stays");
    }
    let pushed = call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x")]);
    assert!(pushed.is_empty(), "nothing pushed for a possessor");
    assert!(gone(&w, item));
}

/// `ItemLocation::RemoveByTag` 0x00761B30: only a count of -1 is all (0x00761B9D); any other negative count takes nothing, the loop ending
/// at once (0x00761BFD). `Inventory::RemoveByTag` 0x00740430 takes the Backpack's matches before the PlotItems' (0x007404BE).
#[test]
fn script_command_removeitemsbytag_0x00761b30_takes_nothing_for_a_negative_count_and_the_plot_items_last() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let make = |w: &mut World| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s("Foo"), I(0), I(1)],
        );
        let [O(item)] = v[..] else { panic!() };
        item
    };
    let (plot, plain) = (make(&mut w), make(&mut w));
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("Foo"), I(-2)]);
    assert!(
        w.get(plot).is_some() && w.get(plain).is_some(),
        "a count of -2 takes nothing"
    );
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("Foo"), I(1)]);
    assert!(gone(&w, plain), "the Backpack's match first");
    assert!(
        w.get(plot).is_some(),
        "the PlotItems' only for what the Backpack did not fill"
    );
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("Foo"), I(-1)]);
    assert!(gone(&w, plot), "-1 takes the PlotItems' too");
}

/// `ScriptBackend::ForScript_MoveItemList` (0x007634B0, from CREATEITEMONOBJECT 0x00673630): every item made is moved into
/// the target in turn (`MoveItemList` 0x00762D60, one `MoveItemToSlot` each): three swords all arrive, and arrows made twice
/// merge onto one stack as any move merges them.
#[test]
fn for_script_move_item_list_0x007634b0_moves_every_item_made_in_turn() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let v = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(3), s("x"), I(0), I(1)],
    );
    let [O(first)] = v[..] else { panic!("{v:?}") };
    let swords: Vec<u32> = w.backpack(c).to_vec();
    assert_eq!(swords.len(), 3, "all three arrive");
    assert!(swords.contains(&first));
    let make_arrows = |w: &mut World| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("arrows"), O(c), I(20), s(""), I(0), I(1)],
        );
        let [O(item)] = v[..] else { panic!("{v:?}") };
        item
    };
    let arrows = make_arrows(&mut w);
    make_arrows(&mut w);
    assert_eq!(w.backpack(c).len(), 4, "the second arrows merged onto the first");
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(arrows)]), [I(40)]);
}

/// CREATEITEMONOBJECT holds the flag 0x10 (`NO_CAN_ADD`) around the moves (0x00673630), so the destination's `CanAdd` passes:
/// a backpack already at its size still takes the item made.
#[test]
fn for_script_move_item_list_0x007634b0_adds_to_a_full_backpack_under_the_flag_0x10() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(1), O(c)]);
    let make = |w: &mut World| {
        let v = call(
            w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = v[..] else { panic!("{v:?}") };
        item
    };
    let (a, b) = (make(&mut w), make(&mut w));
    assert!(
        w.backpack(c).contains(&a) && w.backpack(c).contains(&b),
        "the full pack takes the second"
    );
}

/// An object with no item location (the possessor's slot +0x18 null, the JZ at 0x00763519) has nothing moved into it:
/// CreateItemOnObject on an area makes nothing and answers no item.
#[test]
fn for_script_move_item_list_0x007634b0_moves_nothing_into_an_object_with_no_inventory() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let v = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(area), I(1), s(""), I(0), I(1)],
    );
    assert_eq!(v, [O(OBJECT_INVALID)]);
    assert!(w.get(area).unwrap().inventory.is_empty());
}

/// A sword tagged "x" made on `c`, into its backpack.
fn tagged_sword(w: &mut World, data: &Tables, c: u32) -> u32 {
    let v = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s("x"), I(0), I(1)],
    );
    let [O(item)] = v[..] else { panic!() };
    item
}

/// A sword tagged "x" made on `c` and worn in `slot`.
fn worn_sword(w: &mut World, data: &Tables, c: u32, slot: i32) -> u32 {
    let item = tagged_sword(w, data, c);
    call(w, data, c, EQUIP_ITEM, &[O(c), O(item), I(slot), I(-1)]);
    assert!(w.get(c).unwrap().equipped.values().any(|&i| i == item), "fixture: worn");
    item
}

/// `CCCreature::TakeItemsByTag` 0x006B3410: the backpack's move holding `n` or more (`CMP / JGE` at 0x006B348B), it alone is
/// returned (0x006B34F6) and destroyed: the backpack's matches up to `n`, the equipment never asked.
#[test]
fn take_items_by_tag_0x006b3410_returns_the_backpacks_move_when_it_fills_the_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = worn_sword(&mut w, &data, c, 0);
    let (a, b) = (tagged_sword(&mut w, &data, c), tagged_sword(&mut w, &data, c));
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(1)]);
    let taken = [a, b].iter().filter(|&&i| gone(&w, i)).count();
    assert_eq!(taken, 1, "one of the backpack's, up to the count");
    assert!(!gone(&w, worn), "the equipment is not asked");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(1)]);
    assert!(gone(&w, a) && gone(&w, b));
    assert!(
        w.get(worn).is_some(),
        "exactly the count in the backpack: still not asked"
    );
}

/// 0x006B349A-0x006B34CF: the backpack's move short of `n`, its items are taken out of the backpack, but only the equipment's
/// move is returned; the first is dropped at 0x006B350F, so what it took is out of the backpack and destroyed by no one.
#[test]
fn take_items_by_tag_0x006b3410_leaves_the_backpacks_items_undestroyed_when_short() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = worn_sword(&mut w, &data, c, 0);
    let packed = tagged_sword(&mut w, &data, c);
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(2)]);
    assert!(
        !w.get(c).unwrap().inventory.contains(&packed),
        "taken out of the backpack"
    );
    assert!(!gone(&w, packed), "and destroyed by no one");
    assert!(gone(&w, worn), "the equipment's move is the one destroyed");
}

/// `SUB ESI,[ESP+0x50]` at 0x006B34A7: the equipment is asked for `n` less what the backpack gave, so with one in the
/// backpack and two worn, a count of 2 takes one worn item and leaves the other.
#[test]
fn take_items_by_tag_0x006b3410_asks_the_equipment_for_what_is_left_of_the_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let main = worn_sword(&mut w, &data, c, 0);
    let off = worn_sword(&mut w, &data, c, 1);
    let packed = tagged_sword(&mut w, &data, c);
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(2)]);
    let worn_left = [main, off].iter().filter(|&&i| !gone(&w, i)).count();
    assert_eq!(worn_left, 1, "the equipment asked for 2 - 1");
    assert!(!gone(&w, packed));
    assert!(!w.get(c).unwrap().inventory.contains(&packed));
}

/// 0x006B348B: a count of -1 is never above the backpack's move, so only the backpack's matches go, all of them; a worn match
/// stays.
#[test]
fn take_items_by_tag_0x006b3410_takes_the_backpack_alone_for_all() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = worn_sword(&mut w, &data, c, 0);
    let (a, b) = (tagged_sword(&mut w, &data, c), tagged_sword(&mut w, &data, c));
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(-1)]);
    assert!(gone(&w, a) && gone(&w, b), "every backpack match destroyed");
    assert!(w.get(worn).is_some(), "the equipment is not asked");
    // With nothing in the backpack, -1 still asks no equipment.
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(-1)]);
    assert!(w.get(worn).is_some());
}

/// 0x006B348B: a count of 0, or a negative other than -1, takes nothing from the backpack, and the move's 0 is not below it:
/// the equipment is not asked and nothing is removed, even with nothing in the backpack.
#[test]
fn take_items_by_tag_0x006b3410_removes_nothing_for_zero_or_a_negative_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = worn_sword(&mut w, &data, c, 0);
    for n in [0, -2] {
        call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(n)]);
        assert!(w.get(worn).is_some(), "count {n}: the equipment is not asked");
    }
    let packed = tagged_sword(&mut w, &data, c);
    for n in [0, -2] {
        call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(n)]);
        assert!(
            w.get(c).unwrap().inventory.contains(&packed),
            "count {n}: the backpack keeps it"
        );
        assert!(w.get(worn).is_some());
    }
}

/// `Inventory::RemoveByTag` 0x00740430: the Backpack short of the count (JZ at 0x007404B9), the PlotItems are asked for the
/// whole count again (EBX at 0x007404CF), not what is left: with one backpack match and a plot stack of 5, a count of 3
/// splits 3 off the plot stack, which keeps 2 and stays held.
#[test]
fn inventory_remove_by_tag_0x00740430_asks_the_plot_items_for_the_whole_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let plain = packed_item(&mut w, &data, c, 2, "x");
    let plot = packed_item(&mut w, &data, c, 2, "x");
    {
        let d = w.get_mut(plot).unwrap().item.as_mut().unwrap();
        d.plot = true;
        d.stack = 5;
    }
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(3)]);
    assert!(
        !w.get(c).unwrap().inventory.contains(&plain),
        "the backpack's match taken out"
    );
    assert!(!gone(&w, plain), "and destroyed by no one");
    assert_eq!(
        w.get(plot).unwrap().item.as_ref().unwrap().stack,
        2,
        "3 taken off the plot stack, not 2"
    );
    assert!(
        w.get(c).unwrap().inventory.contains(&plot),
        "the rest of the plot stack stays held"
    );
}

/// `Inventory::RemoveByTag` 0x00740430 appends the PlotItems' items (0x007404ED) but not their count: the move's +0x34 the
/// creature compares with `n` (0x006B348B) is the Backpack's alone. With one backpack match, one plot match and one worn, a
/// count of 2 is short by 1: the worn one is destroyed, the backpack's and the plot item are taken out, destroyed by no one.
#[test]
fn inventory_remove_by_tag_0x00740430_leaves_the_plot_items_out_of_the_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = worn_sword(&mut w, &data, c, 0);
    let plain = tagged_sword(&mut w, &data, c);
    let plot = tagged_sword(&mut w, &data, c);
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(2)]);
    assert!(gone(&w, worn), "the equipment asked for 2 - 1");
    for i in [plain, plot] {
        assert!(!w.get(c).unwrap().inventory.contains(&i), "taken out of the pack");
        assert!(!gone(&w, i), "and destroyed by no one");
    }
}

/// `Inventory::RemoveByTag` 0x00740430 asks the Backpack (+0x8, 0x00740477) and the PlotItems (+0x18, 0x007404C0) alone,
/// never the Money (+0x28): a copper item with the tag stays held, even for all.
#[test]
fn inventory_remove_by_tag_0x00740430_never_takes_the_money() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let copper = packed_item(&mut w, &data, c, crate::game::items::loot::COPPER, "x");
    let plain = packed_item(&mut w, &data, c, 2, "x");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(-1)]);
    assert!(gone(&w, plain), "the backpack's match destroyed");
    assert!(!gone(&w, copper), "the copper is not walked");
    assert!(w.get(c).unwrap().inventory.contains(&copper), "and stays held");
}

/// `Inventory::RemoveByTag` 0x00740430: the Backpack filling a count that is not -1 (its success byte set, `JNZ` at
/// 0x007404BE), the PlotItems are not asked: the backpack's match is destroyed and a plot item with the tag stays held.
#[test]
fn inventory_remove_by_tag_0x00740430_leaves_the_plot_items_when_the_backpack_fills_the_count() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let plain = packed_item(&mut w, &data, c, 2, "x");
    let plot = packed_item(&mut w, &data, c, 2, "x");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(1)]);
    assert!(gone(&w, plain), "the backpack's match destroyed");
    assert!(!gone(&w, plot), "the plot item is not asked");
    assert!(w.get(c).unwrap().inventory.contains(&plot), "and stays held");
}

/// `Inventory::RemoveByTag` 0x00740430: for a count of -1 the PlotItems are asked whatever the Backpack gave (`CMP EBX,-1` at
/// 0x007404BB) and their items follow the Backpack's in the move (0x007404ED), which the command destroys: every match of
/// both lists is gone.
#[test]
fn inventory_remove_by_tag_0x00740430_takes_the_plot_items_too_for_all() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let plain = packed_item(&mut w, &data, c, 2, "x");
    let plot = packed_item(&mut w, &data, c, 2, "x");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    let other = packed_item(&mut w, &data, c, 2, "y");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(c), s("x"), I(-1)]);
    assert!(gone(&w, plain), "the backpack's match destroyed");
    assert!(gone(&w, plot), "the plot item destroyed after it");
    assert!(w.get(c).unwrap().inventory.contains(&other), "another tag stays");
}

/// `Inventory::RemoveByTag` 0x00740430 under `ItemPossessor::TakeItemsByTag` 0x00763070 (the party's): the move is handed on
/// as it is, so with the Backpack short the command (0x007621E0) destroys the Backpack's item and what the PlotItems gave
/// for the whole count: with one backpack match and a plot stack of 5, a count of 3 destroys the match and 3 split off the
/// plot stack, which keeps 2; nothing with the tag is left outside the pack.
#[test]
fn inventory_remove_by_tag_0x00740430_has_the_partys_whole_move_destroyed_when_short() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let party = w.party();
    let plain = packed_item(&mut w, &data, party, 2, "x");
    let plot = packed_item(&mut w, &data, party, 2, "x");
    {
        let d = w.get_mut(plot).unwrap().item.as_mut().unwrap();
        d.plot = true;
        d.stack = 5;
    }
    assert!(
        w.get(party).unwrap().inventory.contains(&plain),
        "fixture: the party holds it"
    );
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(party), s("x"), I(3)]);
    assert!(gone(&w, plain), "the backpack's match destroyed");
    assert_eq!(
        w.get(plot).unwrap().item.as_ref().unwrap().stack,
        2,
        "3 split off the plot stack"
    );
    assert!(w.get(party).unwrap().inventory.contains(&plot), "the rest stays held");
    let left: Vec<u32> = w
        .ids()
        .into_iter()
        .filter(|&i| !gone(&w, i) && w.get(i).is_some_and(|o| &*o.tag == "x"))
        .collect();
    assert_eq!(left, [plot], "the split-off part is destroyed too");
}

/// `ItemPossessor::TakeItemsByTag` 0x00763070, a placeable's and a store's: the one list's remove-by-tag (slot +0xc, CALL at
/// 0x007630A6) returns its move as it is, so with the list short of the count every match is taken and destroyed, not
/// dropped as a creature's Backpack move is; an item of another tag stays.
#[test]
fn take_items_by_tag_0x00763070_hands_a_placeables_and_a_stores_move_on_whole() {
    let data = Tables::new();
    for kind in [ObjectType::Placeable, ObjectType::Store] {
        let mut w = World::default();
        let c = creature(&mut w);
        let holder = w.add(kind, "h", "h", w.module(), Vec3::ZERO);
        let a = packed_item(&mut w, &data, holder, 2, "x");
        let b = packed_item(&mut w, &data, holder, 2, "x");
        let other = packed_item(&mut w, &data, holder, 2, "y");
        assert!(
            w.get(holder).unwrap().inventory.contains(&a),
            "fixture: the {kind:?} holds it"
        );
        call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(holder), s("x"), I(5)]);
        assert!(gone(&w, a) && gone(&w, b), "{kind:?}: every match destroyed");
        assert!(
            !w.get(holder).unwrap().inventory.contains(&a),
            "{kind:?}: out of the list"
        );
        assert!(!gone(&w, other), "{kind:?}: another tag stays");
        assert!(w.get(holder).unwrap().inventory.contains(&other));
    }
}

/// `ItemPossessor::TakeItemsByTag` 0x00763070 for a possessor with no inventory holding the tag: the empty `ItemMove`
/// (0x007617F0, at 0x007630B5) is returned, so nothing is taken and nothing destroyed, an item of the tag held elsewhere
/// included.
#[test]
fn take_items_by_tag_0x00763070_takes_nothing_for_a_possessor_holding_none() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let empty = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let party = w.party();
    let elsewhere = packed_item(&mut w, &data, party, 2, "x");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(empty), s("x"), I(-1)]);
    assert!(!gone(&w, elsewhere), "an item another holds is left");
    assert!(w.get(party).unwrap().inventory.contains(&elsewhere));
    assert!(w.get(empty).unwrap().inventory.is_empty());
}

/// REMOVEITEMSBYTAG (0x006660C0) hands its move to `ScriptBackend::ForScript_RemoveItemsByTag` (0x007621E0, at 0x006661AF):
/// each item's slot 0x198 with 0, so a placeable's match short of the count is out of the chest at once, destroy-pending
/// with its event 0xB due now, and gone only when that event is delivered.
#[test]
fn for_script_remove_items_by_tag_0x007621e0_destroys_the_commands_move_by_its_event() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = placeable(&mut w);
    let item = packed_item(&mut w, &data, chest, 2, "x");
    let other = packed_item(&mut w, &data, chest, 2, "y");
    assert!(w.get(chest).unwrap().inventory.contains(&item), "fixture: held");
    call(&mut w, &data, c, REMOVE_ITEMS_BY_TAG, &[O(chest), s("x"), I(3)]);
    assert!(!w.get(chest).unwrap().inventory.contains(&item), "out of the chest");
    let o = w.get(item).expect("not destroyed before its event");
    assert!(o.destroy_pending);
    assert_eq!(crate::world::destroy::due_at(&w, item), Some(w.now));
    w.destroy_due();
    assert!(w.get(item).is_none(), "its event 0xB destroys it");
    assert!(w.get(chest).unwrap().inventory.contains(&other), "another tag stays");
}

/// `ScriptCommand::MOVEITEM` 0x00665EF0: g_inventoryFlags is OR'd with 0x10 around `ForScript_MoveItem` (0x00665FCF), so a
/// target with no room still takes the item.
#[test]
fn script_command_moveitem_0x00665ef0_ignores_the_targets_room() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
    call(&mut w, &data, c, SET_MAX_INVENTORY_SIZE, &[I(1), O(other)]);
    let mut made = Vec::new();
    for _ in 0..2 {
        let v = call(
            &mut w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
        );
        let [O(item)] = v[..] else { panic!() };
        made.push(item);
    }
    for item in &made {
        call(&mut w, &data, c, MOVE_ITEM, &[O(c), O(other), O(*item)]);
    }
    assert_eq!(w.get(other).unwrap().inventory.len(), 2, "past its one slot");
}

/// `ItemLocation::Add` (0x00762240) skips every merge while bit 0 of the global item flags is set (0x0076231D): an item that could
/// stack on an entry is placed as its own, and merges again once the flag is clear.
#[test]
fn an_add_with_the_merge_flag_places_the_item_as_its_own_entry() {
    let data = Tables::new();
    let mut w = World::default();
    let (hero, party) = (w.hero(), w.party());
    let make = |w: &mut World| {
        call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r("arrows"), O(hero), I(5), s(""), I(0), I(1)],
        );
    };
    make(&mut w);
    make(&mut w);
    assert_eq!(w.get(party).unwrap().inventory.len(), 1, "merged");
    w.inventory_flags = super::NO_MERGE;
    make(&mut w);
    assert_eq!(w.get(party).unwrap().inventory.len(), 2, "its own entry");
}

/// `CCItem::HandleMessage_AttachRuneToItemMessage` (0x00759B00) has no `rune != item` test: an item given itself as a rune goes
/// through `ForScript_RemoveItem` and fills the slot.
#[test]
fn attach_rune_0x00759b00_does_not_refuse_the_item_as_its_own_rune() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "runecount".into(), 2), 0);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 2), 2);
    let mut w = World::default();
    let sword = w.add(ObjectType::Item, "sword", "sword", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(sword).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 2,
        material: 60,
        ..ItemTemplate::default()
    }));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.world
        .get_mut(sword)
        .unwrap()
        .locals
        .ints
        .insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    f.fit_runes(sword);
    assert!(crate::game::items::runes::attach_rune(&mut f, sword, sword, 0));
    assert_eq!(f.item(sword).unwrap().runes, [sword, OBJECT_INVALID]);
}

/// `CCItem::LoadFromStruct` (0x00758340) reads field 0x3F6D into the heraldry byte (+0x46C) where the save has it; a save without
/// the field leaves the template's.
#[test]
fn a_saved_items_heraldry_byte_is_restored_where_the_save_has_it() {
    let mut data = Tables::new();
    data.items.insert(
        "ring".into(),
        ItemTemplate {
            heraldry: 3,
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = |heraldry| SavedItem {
        resref: "ring".into(),
        stack: 1,
        heraldry,
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved(Some(7)), Holding::Pack).unwrap();
    assert_eq!(f.world.get(id).unwrap().item.as_ref().unwrap().heraldry, 7);
    let id = restore_item(&mut f, c, &saved(None), Holding::Pack).unwrap();
    assert_eq!(f.world.get(id).unwrap().item.as_ref().unwrap().heraldry, 3);
}

/// `CCItem::LoadFromStruct` (0x00758340) passes the saved ItemAbilityID (0x3F3) to SetItemAbilityId as it is
/// (0x00758489-0x00758491): 0 and a negative one replace the template's ability as a positive one does.
#[test]
fn load_from_struct_0x00758340_takes_the_saved_ability_as_it_is() {
    let mut data = Tables::new();
    data.items.insert(
        "ring".into(),
        ItemTemplate {
            ability: 300,
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    for ability in [7, 0, -1] {
        let saved = SavedItem {
            resref: "ring".into(),
            stack: 1,
            ability,
            ..SavedItem::default()
        };
        let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
        assert_eq!(f.world.get(id).unwrap().item.as_ref().unwrap().ability, ability);
    }
}

/// 0x00758340: the shown on-hit visual (0x3F69) and its power (0x3F6A) are read only where the save has them
/// (0x007585E9-0x00758651); a save without them leaves what the template load gave.
#[test]
fn load_from_struct_0x00758340_leaves_the_shown_visual_where_the_save_lacks_it() {
    let mut data = Tables::new();
    let template = ItemTemplate {
        properties: vec![(1002, 2)],
        ..ItemTemplate::default()
    };
    data.items.insert("ring".into(), template.clone());
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "ring".into(),
        stack: 1,
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    let i = f.world.get(id).unwrap().item.as_ref().unwrap();
    let made = ItemData::of(&template);
    assert_eq!(
        (i.property_vfx.current, i.property_vfx.power),
        (made.property_vfx.current, made.property_vfx.power)
    );
}

/// 0x00758340: the saved rune list (0x3FB) grows the item's slots to its length, new slots -1 (0x00758877-0x00758880), and
/// each named entry makes its rune from its template into its slot (0x007588E8, 0x0075892C); an empty entry leaves its
/// slot empty.
#[test]
fn load_from_struct_0x00758340_makes_each_saved_rune_into_its_slot() {
    let mut data = Tables::new();
    data.items.insert("ring".into(), ItemTemplate::default());
    data.items.insert(
        "gem".into(),
        ItemTemplate {
            tag: "gem".into(),
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "ring".into(),
        stack: 1,
        subitems: vec![String::new(), "gem".into()],
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    let runes = f.item(id).unwrap().runes.clone();
    assert_eq!(runes.len(), 2);
    assert_eq!(runes[0], OBJECT_INVALID);
    assert_eq!(f.world.get(runes[1]).unwrap().resref, "gem");
}

/// 0x00758340 sets the saved MaterialType (0x3F66, SetItemMaterialType at 0x00758778, which sizes the rune slots) before it
/// reads the runes (0x0075880C): a saved material with no slots does not take away the runes the list then puts in.
#[test]
fn load_from_struct_0x00758340_sizes_the_slots_by_the_material_before_the_runes() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "runecount".into(), 2), 0);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 2), 2);
    let mut locals = crate::world::state::script_variables::Locals::default();
    locals.ints.insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    data.items.insert(
        "blade".into(),
        ItemTemplate {
            base_item: 2,
            material: 60,
            locals,
            ..ItemTemplate::default()
        },
    );
    data.items.insert("gem".into(), ItemTemplate::default());
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = |material, subitems: Vec<String>| SavedItem {
        resref: "blade".into(),
        stack: 1,
        material,
        subitems,
        ..SavedItem::default()
    };
    // Material type 60 (Material 2): two slots; one rune named fills the first.
    let id = restore_item(&mut f, c, &saved(60, vec!["gem".into()]), Holding::Pack).unwrap();
    let runes = f.item(id).unwrap().runes.clone();
    assert_eq!((runes.len(), runes[1]), (2, OBJECT_INVALID));
    assert_ne!(runes[0], OBJECT_INVALID);
    // Material type 82 (Material 0): no slots, then the list's two entries grow them back.
    let id = restore_item(&mut f, c, &saved(82, vec![String::new(), "gem".into()]), Holding::Pack).unwrap();
    let runes = f.item(id).unwrap().runes.clone();
    assert_eq!((runes.len(), runes[0]), (2, OBJECT_INVALID));
    assert_ne!(runes[1], OBJECT_INVALID);
}

/// 0x00758340 takes droppable (0x3F60), stealable (0x3F67), damaged (0x3F61, `SetDamaged` at 0x00758455), irremovable
/// (0x3F64), indestructible (0x3F65) and infinite (0x3F68, the +0x650 attribute's setter at 0x007587CF) from the save, each
/// as true or false, over the template's.
#[test]
fn load_from_struct_0x00758340_takes_the_saved_flags() {
    let mut data = Tables::new();
    data.items.insert(
        "ring".into(),
        ItemTemplate {
            damaged: true,
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let flags = |f: &mut Functions<'_>, on: bool| {
        let saved = SavedItem {
            resref: "ring".into(),
            stack: 1,
            droppable: on,
            stealable: on,
            damaged: on,
            irremovable: on,
            indestructible: on,
            props: ItemProps {
                infinite: on,
                ..ItemProps::default()
            },
            ..SavedItem::default()
        };
        let id = restore_item(f, c, &saved, Holding::Pack).unwrap();
        let i = f.world.get(id).unwrap().item.as_ref().unwrap();
        [
            i.droppable,
            i.stealable,
            i.damaged,
            i.irremovable,
            i.indestructible,
            i.props.infinite,
        ]
    };
    assert_eq!(flags(&mut f, true), [true; 6]);
    assert_eq!(flags(&mut f, false), [false; 6]);
}

/// 0x00758340 sets the saved ItemStackSize (0x3EA) as the item's stack, over the template's (the item's slot 0x1CC,
/// `SetStackSize` 0x00752BA0, at 0x0075841D).
#[test]
fn load_from_struct_0x00758340_takes_the_saved_stack() {
    let mut data = Tables::new();
    data.items.insert(
        "arrow".into(),
        ItemTemplate {
            stack: 3,
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "arrow".into(),
        stack: 34,
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    assert_eq!(f.world.get(id).unwrap().item.as_ref().unwrap().stack, 34);
}

/// 0x00758340 takes the saved ItemCraftingRecipeID (0x3FC, +0x670, at 0x0075867D) and ItemCost (0x3E9, +0x5A8, at
/// 0x007586DA) over the template's: the cost is the saved one, not one counted again.
#[test]
fn load_from_struct_0x00758340_takes_the_saved_recipe_and_cost() {
    let mut data = Tables::new();
    data.items.insert(
        "plan".into(),
        ItemTemplate {
            cost: 100,
            crafting_recipe: 11,
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let saved = SavedItem {
        resref: "plan".into(),
        stack: 1,
        value: 1320,
        props: ItemProps {
            crafting_recipe: 4,
            ..ItemProps::default()
        },
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    let i = f.world.get(id).unwrap().item.as_ref().unwrap();
    assert_eq!((i.props.crafting_recipe, i.value), (4, 1320));
}

/// 0x00758340 runs the base object's load first (`CCObject::LoadFromStruct` 0x00698ED0 at 0x0075838F: the tag, the plot
/// byte 0x3F7A, the variables) and ends by registering the item with the module under its tag and id (`SetNamedSlot`
/// 0x00602650 at 0x00758991): the item is the object of its saved id, under its saved tag.
#[test]
fn load_from_struct_0x00758340_loads_the_base_object_and_registers_the_item_under_its_tag() {
    let mut data = Tables::new();
    data.items.insert(
        "ring".into(),
        ItemTemplate {
            tag: "ring_tag".into(),
            ..ItemTemplate::default()
        },
    );
    let (mut w, c) = rigged(&data);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let mut locals = crate::world::state::script_variables::Locals::default();
    locals.ints.insert("COUNTER".into(), 5);
    let saved = SavedItem {
        id: 0x00A0_0001,
        resref: "ring".into(),
        tag: "kept".into(),
        stack: 1,
        plot: true,
        locals,
        ..SavedItem::default()
    };
    let id = restore_item(&mut f, c, &saved, Holding::Pack).unwrap();
    assert_eq!(id, saved.id);
    let o = f.world.get(id).unwrap();
    assert_eq!(&*o.tag, "kept");
    assert_eq!(o.locals.ints.get("COUNTER"), Some(&5));
    assert!(o.item.as_ref().unwrap().plot);
}

/// bitm_base (table 6) holding the given (row, column, value) cells, nothing else.
fn inventory_sizes(cells: &[(i32, &str, i32)]) -> Tables {
    let mut data = Tables::new();
    for (row, column, value) in cells {
        data.ints.insert((BITM_BASE, column.to_string(), *row), *value);
    }
    data
}

/// `CItem::GetInventorySize` (0x00A66570): the width is bitm_base's InvSlotWidth (0xABC4B477, 0x00A66593) at the base item's
/// row, not another row's.
#[test]
fn get_inventory_size_0x00a66570_width_is_the_rows_inv_slot_width() {
    let data = inventory_sizes(&[
        (301, "invslotwidth", 2),
        (301, "invslotheight", 3),
        (302, "invslotwidth", 1),
    ]);
    assert_eq!(get_inventory_size(&data, 301)[0], 2);
    assert_eq!(get_inventory_size(&data, 302)[0], 1);
}

/// `CItem::GetInventorySize` (0x00A66570): the height is bitm_base's InvSlotHeight (0xDC0F6A8A, 0x00A665A5) at the base
/// item's row, not the width nor another row's.
#[test]
fn get_inventory_size_0x00a66570_height_is_the_rows_inv_slot_height() {
    let data = inventory_sizes(&[
        (301, "invslotwidth", 2),
        (301, "invslotheight", 3),
        (302, "invslotheight", 1),
    ]);
    assert_eq!(get_inventory_size(&data, 301), [2, 3]);
    assert_eq!(get_inventory_size(&data, 302)[1], 1);
}

/// `CItem::GetInventorySize` (0x00A66570): both start at -1 (0x00A66579, 0x00A66582) and `CRules::GetInt` (0x00A2CCC0)
/// writes only a cell it finds, so each missing cell is -1 on its own and a row the table lacks is [-1, -1].
#[test]
fn get_inventory_size_0x00a66570_each_missing_cell_is_minus_one_independently() {
    let data = inventory_sizes(&[(302, "invslotwidth", 2), (304, "invslotheight", 3)]);
    assert_eq!(get_inventory_size(&data, 302), [2, -1]);
    assert_eq!(get_inventory_size(&data, 304), [-1, 3]);
    assert_eq!(get_inventory_size(&data, 303), [-1, -1]);
}

/// `CCItem::AddProperty` (0x00756800): after the property is stored, the item's holder is told through its slot 0x28 (the
/// CALL at 0x00756918); a backpack's is `ListItemLocation::ReAddItem` (0x007CA770), which takes the item out whole and adds it
/// again, so it goes to its place afresh: after an item of another kind that was behind it.
#[test]
fn add_property_0x00756800_re_adds_the_item_to_its_backpack() {
    /// Fixture: an item property's id.
    const PROPERTY: i32 = 1001;
    /// Fixture: its power.
    const POWER: i32 = 2;
    /// Fixture: a base item row.
    const FIRST: i32 = 2;
    /// Fixture: another base item row, so the two items don't merge.
    const SECOND: i32 = 3;
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let party = w.party();
    let (a, b) = (made(&mut w, FIRST), made(&mut w, SECOND));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.move_into(a, party) && f.move_into(b, party));
    let (first, second) = (f.world.backpack(party)[0], f.world.backpack(party)[1]);
    assert!(f.add_item_property(first, PROPERTY, POWER));
    assert_eq!(f.world.backpack(party), [second, first]);
}

/// `CCItem::SetDamaged` (0x00753250), SetItemDamaged's: for an item not worn the attribute is set and the holder told through its
/// slot 0x28, a backpack's `ReAddItem` (0x007CA770), so the item goes to its place afresh, after an item of another kind that was
/// behind it, as `AddProperty`'s re-add does.
#[test]
fn set_damaged_0x00753250_re_adds_an_item_not_worn_to_its_backpack() {
    use crate::scripting::commands::names::SET_ITEM_DAMAGED;
    /// Fixture: a base item row.
    const FIRST: i32 = 2;
    /// Fixture: another base item row, so the two items don't merge.
    const SECOND: i32 = 3;
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let party = w.party();
    let hero = w.hero();
    let (a, b) = (made(&mut w, FIRST), made(&mut w, SECOND));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(f.move_into(a, party) && f.move_into(b, party));
    let (first, second) = (w.backpack(party)[0], w.backpack(party)[1]);
    call(&mut w, &data, hero, SET_ITEM_DAMAGED, &[O(first), I(1)]);
    assert!(w.get(first).unwrap().item.as_ref().unwrap().damaged);
    assert_eq!(w.backpack(party), [second, first]);
}

/// `CCParty`'s OnItemAdded (0x006313DA) marks the pack full when an add leaves the backpack's entries at its limit, and the party's
/// update takes the mark at its next half-second step (0x00630FF8, 0x00631005), raising INVENTORY_FULL to the module.
#[test]
fn an_add_that_fills_the_partys_pack_marks_it_full_until_the_partys_update() {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let party = w.party();
    /// Fixture: a pack two entries big.
    const PACK: i32 = 2;
    w.set_max_slots(party, PACK);
    let make = |w: &mut World| {
        call(
            w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r("boots.uti"), O(hero), I(1), s(""), I(0), I(1)],
        );
    };
    make(&mut w);
    assert!(!w.party_state.inventory_full);
    make(&mut w);
    assert!(w.party_state.inventory_full);
    // The update's clock past its half second.
    crate::game::party::follow::party_follow(&mut Functions::new(&mut w), 1.0, None);
    assert!(!w.party_state.inventory_full);
}

// `CCItem::ReadEntryFields` (0x00753710): a list entry's StackSize, Droppable, Stealable and Infinite read over the item
// just made from its `.uti`, each with the item's own value as the default.

/// A backpack-list entry naming only its `.uti`: no field of its own.
fn listed_entry(resref: &str) -> TemplateItem {
    TemplateItem {
        resref: resref.into(),
        slot: 255,
        set: -1,
        ..TemplateItem::default()
    }
}

/// The tables, with "quiver": arrows whose own `.uti` stack is 5.
fn entry_tables() -> Tables {
    let mut data = Tables::new();
    let quiver = ItemTemplate {
        stack: 5,
        ..data.items["arrows"].clone()
    };
    data.items.insert("quiver".into(), quiver);
    data
}

/// The items a placeable holds after its template's list of `entries` is loaded, in its inventory's order.
fn loaded_from_list(entries: &[TemplateItem]) -> Vec<ItemData> {
    let mut data = entry_tables();
    data.placeables.insert("box".into(), entries.to_vec());
    let mut w = World::default();
    let chest = w.add(ObjectType::Placeable, "box", "box", OBJECT_INVALID, Vec3::ZERO);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    give_placeable_items(&mut f, chest, "box");
    w.get(chest)
        .unwrap()
        .inventory
        .iter()
        .map(|i| w.get(*i).unwrap().item.clone().unwrap())
        .collect()
}

/// StackSize, when the entry has it, is set as read through `SetStackSize` (0x00752BA0): neither raised to 1 nor clamped to
/// the base item's StackSize (99 for arrows).
#[test]
fn read_entry_fields_0x00753710_sets_the_entrys_stack_size_as_read() {
    let over = loaded_from_list(&[TemplateItem {
        stack: Some(150),
        ..listed_entry("arrows")
    }]);
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].stack, 150);
    let zero = loaded_from_list(&[TemplateItem {
        stack: Some(0),
        ..listed_entry("sword")
    }]);
    assert_eq!(zero.len(), 1);
    assert_eq!(zero[0].stack, 0);
}

/// An entry without StackSize leaves the stack the item was made with (the default is the item's own, 0x00753725).
#[test]
fn read_entry_fields_0x00753710_without_stack_size_keeps_the_items_own_stack() {
    let items = loaded_from_list(&[listed_entry("quiver")]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].stack, 5);
}

/// Droppable, when the entry has it, sets the flag where the byte is not 0 and clears it where it is (+0x4B0, 0x0075378D).
#[test]
fn read_entry_fields_0x00753710_sets_droppable_from_the_entry() {
    let items = loaded_from_list(&[
        TemplateItem {
            droppable: Some(true),
            ..listed_entry("sword")
        },
        TemplateItem {
            droppable: Some(false),
            ..listed_entry("robe")
        },
    ]);
    assert_eq!(items.iter().map(|i| i.droppable).collect::<Vec<_>>(), [true, false]);
}

/// An entry without Droppable leaves the item's own flag: a made item's is 0 (the template load's default).
#[test]
fn read_entry_fields_0x00753710_without_droppable_keeps_the_items_own() {
    let items = loaded_from_list(&[listed_entry("sword")]);
    assert_eq!(items.len(), 1);
    assert!(!items[0].droppable);
}

/// Stealable, when the entry has it, sets the flag where the byte is not 0 (+0x4B1, 0x007537A5), apart from Droppable.
#[test]
fn read_entry_fields_0x00753710_sets_stealable_from_the_entry_apart_from_droppable() {
    let items = loaded_from_list(&[
        TemplateItem {
            stealable: Some(true),
            droppable: Some(false),
            ..listed_entry("sword")
        },
        TemplateItem {
            stealable: Some(false),
            droppable: Some(true),
            ..listed_entry("robe")
        },
    ]);
    assert_eq!(
        items.iter().map(|i| (i.stealable, i.droppable)).collect::<Vec<_>>(),
        [(true, false), (false, true)]
    );
}

/// An entry without Stealable leaves the item's own flag, 0 for a made item.
#[test]
fn read_entry_fields_0x00753710_without_stealable_keeps_the_items_own() {
    let items = loaded_from_list(&[listed_entry("sword")]);
    assert_eq!(items.len(), 1);
    assert!(!items[0].stealable);
}

/// Infinite, when the entry has it, sets the item's infinite flag where the byte is not 0 (+0x650's setter, 0x007537E1).
#[test]
fn read_entry_fields_0x00753710_sets_infinite_from_the_entry() {
    let items = loaded_from_list(&[
        TemplateItem {
            infinite: Some(true),
            ..listed_entry("sword")
        },
        TemplateItem {
            infinite: Some(false),
            ..listed_entry("robe")
        },
    ]);
    assert_eq!(
        items.iter().map(|i| i.props.infinite).collect::<Vec<_>>(),
        [true, false]
    );
}

/// An entry without Infinite leaves the item's own flag, not infinite for a made item.
#[test]
fn read_entry_fields_0x00753710_without_infinite_keeps_the_items_own() {
    let items = loaded_from_list(&[listed_entry("sword")]);
    assert_eq!(items.len(), 1);
    assert!(!items[0].props.infinite);
}

/// Each field is read on its own: an entry with Stealable alone changes that and leaves the stack, Droppable and Infinite
/// as the item was made.
#[test]
fn read_entry_fields_0x00753710_reads_each_field_on_its_own() {
    let items = loaded_from_list(&[TemplateItem {
        stealable: Some(true),
        ..listed_entry("quiver")
    }]);
    assert_eq!(items.len(), 1);
    let i = &items[0];
    assert_eq!(
        (i.stack, i.droppable, i.stealable, i.props.infinite),
        (5, false, true, false)
    );
}

/// A creature's Equip_ItemList goes through the same entry reader (`LoadEquipItemList` 0x006BCC30): a worn item takes its
/// entry's Droppable and Stealable, and keeps its own stack where the entry has none.
#[test]
fn read_entry_fields_0x00753710_serves_the_equipped_list_too() {
    let mut data = entry_tables();
    data.creatures.get_mut("mage").unwrap().equipped[0] = TemplateItem {
        slot: 4,
        droppable: Some(true),
        stealable: Some(true),
        ..listed_entry("robe")
    };
    let mut w = World::default();
    let c = creature(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    give_template_items(&mut f, c, "mage.utc");
    let robe = w.get(c).unwrap().equipped[&4];
    let i = w.get(robe).unwrap().item.as_ref().unwrap();
    assert_eq!((i.stack, i.droppable, i.stealable), (1, true, true));
}

/// The entry's StackSize is set before the add (0x00753800 before `Backpack::Add` 0x00762240), so two entries of one
/// stackable item merge into one stack of both sizes.
#[test]
fn read_entry_fields_0x00753710_sets_the_stack_before_the_add_merges() {
    let items = loaded_from_list(&[
        TemplateItem {
            stack: Some(3),
            ..listed_entry("arrows")
        },
        TemplateItem {
            stack: Some(4),
            ..listed_entry("arrows")
        },
    ]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].stack, 7);
}

/// A store's stock is read by the same entry reader (`Store::ReadFields` 0x007EBDD0 -> 0x00761EC0): an entry's Infinite
/// makes the stocked item infinite, and one without StackSize keeps the item's own stack.
#[test]
fn read_entry_fields_0x00753710_serves_a_stores_stock() {
    let data = entry_tables();
    let mut w = World::default();
    let store = w.add(ObjectType::Store, "store", "store", w.module(), Vec3::ZERO);
    let template = crate::game::store::StoreTemplate {
        items: vec![crate::game::store::StoreStock {
            resref: "quiver".into(),
            stack: None,
            infinite: true,
        }],
        ..Default::default()
    };
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    crate::game::store::load::load(
        &mut f,
        store,
        Some(&template),
        crate::game::store::load::Source::Area(&Default::default()),
    );
    let held = w.get(store).unwrap().inventory.clone();
    assert_eq!(held.len(), 1);
    let i = w.get(held[0]).unwrap().item.as_ref().unwrap();
    assert_eq!(
        (i.stack, i.props.infinite, i.droppable, i.stealable),
        (5, true, false, false)
    );
}

// `Stub::GetDword_0xE8` (0x0069A0D0): the item holder's slot 2 (the holder at +0x70), its +0xE8, the item's +0x158: the
// object's own effect record, the one the apply adds to and GetItemVisualEffectsIDs (0x00673BE0) lists.

/// The boots from the tables, made in the creature's backpack.
fn backpack_boots(w: &mut World, data: &Tables, c: u32) -> u32 {
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!("{made:?}") };
    boots
}

/// The ids GetItemVisualEffectsIDs answers for an object.
fn listed_vfx_ids(w: &mut World, data: &Tables, c: u32, item: u32) -> Vec<Value> {
    let got = call(w, data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(item)]);
    let [Value::Array(0x40, ids)] = &got[..] else {
        panic!("{got:?}")
    };
    ids.to_vec()
}

/// The record GetItemVisualEffectsIDs reads is the one AddItemVisualEffect writes into: the effect added is listed, by the
/// id it was given (not the row).
#[test]
fn get_dword_0xe8_0x0069a0d0_lists_the_effect_the_apply_added() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    assert!(listed_vfx_ids(&mut w, &data, c, boots).is_empty());
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let id = w.get(boots).unwrap().effects[0].id;
    assert_eq!(listed_vfx_ids(&mut w, &data, c, boots), [I(id)]);
}

/// The record is the item's own wherever it is: an effect added in the backpack is listed the same once the item is worn,
/// and one added while worn is listed the same once it is back in the backpack.
#[test]
fn get_dword_0xe8_0x0069a0d0_reads_the_items_own_record_worn_or_stored() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let stored = w.get(boots).unwrap().effects[0].id;
    assert_eq!(
        call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]),
        [I(1)]
    );
    assert_eq!(listed_vfx_ids(&mut w, &data, c, boots), [I(stored)]);
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    let worn = w.get(boots).unwrap().effects[1].id;
    assert_eq!(listed_vfx_ids(&mut w, &data, c, boots), [I(stored), I(worn)]);
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert_eq!(listed_vfx_ids(&mut w, &data, c, boots), [I(stored), I(worn)]);
}

/// The record is the item's, not its wearer's: a visual effect on the creature wearing the item is not listed for the item,
/// and the item's own is not the creature's.
#[test]
fn get_dword_0xe8_0x0069a0d0_is_not_the_wearers_record() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(255), I(-1)]);
    call(&mut w, &data, c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let own = w.get(boots).unwrap().effects[0].clone();
    let mut on_wearer = own.clone();
    on_wearer.id = own.id + 1000;
    w.get_mut(c).unwrap().effects.push(on_wearer);
    assert_eq!(listed_vfx_ids(&mut w, &data, c, boots), [I(own.id)]);
    assert!(!w.get(c).unwrap().effects.iter().any(|e| e.id == own.id));
}

// `Stub::NoOp` (0x005BDCF0): the item's virtual slot +0x64, a bare `RET`, called last by the item's setters, its stack's
// use and its entry reader. It changes nothing: what the caller set is all there is.

/// The sword from the tables, made in the creature's backpack.
fn backpack_sword(w: &mut World, data: &Tables, c: u32) -> u32 {
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(sword)] = made[..] else { panic!("{made:?}") };
    sword
}

/// SetItemIndestructible (`ForScript_SetItemIndestructible` 0x00752C30) ends in the item's slot +0x64, the empty 0x005BDCF0:
/// the flag is set and nothing else of the item changes.
#[test]
fn no_op_0x005bdcf0_after_set_item_indestructible_leaves_the_item_as_set() {
    use crate::scripting::commands::names::{IS_ITEM_INDESTRUCTIBLE, SET_ITEM_INDESTRUCTIBLE};
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = backpack_sword(&mut w, &data, c);
    let before = w.get(sword).unwrap().item.clone().unwrap();
    call(&mut w, &data, c, SET_ITEM_INDESTRUCTIBLE, &[O(sword), I(1)]);
    assert_eq!(call(&mut w, &data, c, IS_ITEM_INDESTRUCTIBLE, &[O(sword)]), [I(1)]);
    let after = w.get(sword).unwrap().item.clone().unwrap();
    assert_eq!(
        after,
        ItemData {
            indestructible: true,
            ..before
        }
    );
    assert!(w.get(c).unwrap().inventory.contains(&sword));
}

/// SetItemAbilityId (0x00752D80) ends in the same empty slot +0x64: the ability is the one set and nothing else of the item
/// changes; the item stays with its holder.
#[test]
fn no_op_0x005bdcf0_after_set_item_ability_id_leaves_only_the_ability_set() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = backpack_sword(&mut w, &data, c);
    let before = w.get(sword).unwrap().item.clone().unwrap();
    call(&mut w, &data, c, SET_ITEM_ABILITY_ID, &[O(sword), I(300), I(1)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ABILITY_ID, &[O(sword)]), [I(300)]);
    let after = w.get(sword).unwrap().item.clone().unwrap();
    assert_eq!(after, ItemData { ability: 300, ..before });
    assert!(w.get(c).unwrap().inventory.contains(&sword));
}

/// The item's event 0x10 (`CCItem::EventHandler` 0x00753B10) sets the stack (slot 0x1CC) and then calls the empty slot
/// +0x64: a stack of 3 is 2 after, the item still held and otherwise as it was.
#[test]
fn no_op_0x005bdcf0_after_a_stack_is_used_leaves_it_one_lower_and_held() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, 2);
    w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 3;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    f.put_in(c, item);
    let before = f.item(item).unwrap().clone();
    f.consume_one(item);
    assert_eq!(f.item(item).unwrap(), &ItemData { stack: 2, ..before });
    assert!(f.world.get(c).unwrap().inventory.contains(&item));
}

/// The item's event 0x10 (`CCItem::EventHandler` 0x00753B10) with a stack below 2 (`JLE` at 0x00753B43) calls its slot 0x198
/// with 0 (0x00753B68, CALL EDX at 0x00753B6C: `CCItem::ForScript_DestroyObject` 0x00752C90): the item leaves its holder at
/// once (0x00752CA7) but stays until its event 0xB (0x00752CBB) is delivered.
#[test]
fn event_handler_0x00753b10_takes_the_last_one_out_and_queues_its_destroy() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
        f.consume_one(item);
    }
    assert!(
        !w.get(c).unwrap().inventory.contains(&item),
        "00752ca7: out of its holder"
    );
    let x = w.get(item).expect("not destroyed before its event");
    assert!(x.destroy_pending);
    assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
    assert_eq!(crate::world::destroy::due_at(&w, item), Some(w.now));
    w.destroy_due();
    assert!(w.get(item).is_none());
}

/// The item's event 0x10 (`CCItem::EventHandler` 0x00753B10): a stack of 0 is below 2 too (`CMP EAX, 0x1` / `JLE` at
/// 0x00753B40): no stack of -1, but the slot 0x198 with 0, out of its holder and its destroy queued.
#[test]
fn event_handler_0x00753b10_a_stack_of_0_is_taken_out_and_its_destroy_queued() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, 2);
    w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 0;
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
        f.consume_one(item);
    }
    assert!(!w.get(c).unwrap().inventory.contains(&item));
    let x = w.get(item).expect("not destroyed before its event");
    assert_eq!(x.item.as_ref().unwrap().stack, 0, "the stack is not set below 0");
    assert!(x.destroy_pending);
}

/// The item's event 0xB (`CCItem::EventHandler` 0x00753B10): an item not destroyable (+0x2BC clear, the `JZ` at 0x00753B7C)
/// is not taken from its holder, and the base handler (0x00698A50) does not destroy it: it stays held, no
/// INVENTORY_REMOVED raised.
#[test]
fn event_handler_0x00753b10_destroy_of_an_item_not_destroyable_leaves_it_held() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let c = w.hero();
    let item = made(&mut w, 2);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        f.put_in(c, item);
    }
    w.get_mut(item).unwrap().state.insert("destroyable", 0);
    w.take_due_events_for_test();
    crate::world::destroy::queue(&mut w, item, 0.0);
    w.destroy_due();
    // The hero's backpack is the party's pack (`World::pack_of`), its holder.
    let holder = w.pack_of(c);
    assert!(w.get(holder).unwrap().inventory.contains(&item), "still held");
    assert_eq!(w.get(item).unwrap().item.as_ref().unwrap().owner, holder);
    let removed = w
        .take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_INVENTORY_REMOVED)
        .count();
    assert_eq!(removed, 0);
}

/// The item's event 0xB (`CCItem::EventHandler` 0x00753B10): a destroyable item with no possessor (`GetItemPossessorById`
/// null, the `JZ` at 0x00753B92) gets no removal, and the base handler (0x00698A50) destroys it.
#[test]
fn event_handler_0x00753b10_destroy_of_an_unheld_item_removes_nothing_and_destroys_it() {
    let data = Tables::new();
    let (mut w, _) = rigged(&data);
    let item = made(&mut w, 2);
    w.take_due_events_for_test();
    crate::world::destroy::queue(&mut w, item, 0.0);
    w.destroy_due();
    assert!(w.get(item).is_none(), "destroyed");
    let removed = w
        .take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_INVENTORY_REMOVED)
        .count();
    assert_eq!(removed, 0, "no holder to tell");
}

/// `CCItem::ReadEntryFields` (0x00753710) calls the empty slot +0x64 last: the item is the `.uti`'s with the entry's fields
/// over it, nothing more.
#[test]
fn no_op_0x005bdcf0_after_read_entry_fields_leaves_the_entrys_values() {
    let plain = loaded_from_list(&[listed_entry("quiver")]);
    let read = loaded_from_list(&[TemplateItem {
        stack: Some(9),
        droppable: Some(true),
        stealable: Some(true),
        infinite: Some(true),
        ..listed_entry("quiver")
    }]);
    assert_eq!((plain.len(), read.len()), (1, 1));
    let mut want = plain[0].clone();
    want.stack = 9;
    want.droppable = true;
    want.stealable = true;
    want.props.infinite = true;
    assert_eq!(read[0], want);
}

/// A template whose fields are plain, for the template load's tests (`CCItem::ReadFields` 0x007572D0).
fn plain_template() -> ItemTemplate {
    ItemTemplate {
        base_item: 2,
        stack: 1,
        tag: "plain".into(),
        ability: -1,
        ..ItemTemplate::default()
    }
}

/// The PropertiesList through `AddProperty` (0x007577A8), in order: an entry whose id or power is -1 (the reads' default,
/// 0x0075775E and 0x00757776) is passed over (0x007577A0), a power of 0 stays, and an id the item already has is refused.
#[test]
fn a_template_load_adds_its_properties_but_the_ones_with_a_minus_one_or_a_repeated_id() {
    let t = ItemTemplate {
        properties: vec![(1, 2), (-1, 3), (4, -1), (5, 0), (1, 7), (6, 1)],
        ..plain_template()
    };
    let i = ItemData::of(&t);
    assert_eq!(i.props.properties, [1, 5, 6]);
    assert_eq!(i.props.powers, [2, 0, 1]);
}

/// The on-hit id and power are one more property after the list's (0x007577D3) where the id is not 200000 and the power
/// is above 0 (0x00757657, 0x0075766D); else none is added for them.
#[test]
fn a_template_load_adds_the_on_hit_property_last_where_it_has_an_id_and_a_power_above_zero() {
    use crate::game::items::NO_ON_HIT_PROPERTY;
    let of = |on_hit| {
        let i = ItemData::of(&ItemTemplate {
            properties: vec![(1, 2), (5, 0)],
            on_hit,
            ..plain_template()
        });
        (i.props.properties, i.props.powers, i.props.property_effects)
    };
    assert_eq!(of((9, 3)), (vec![1, 5, 9], vec![2, 0, 3], vec![-1; 3]));
    let none = (vec![1, 5], vec![2, 0], vec![-1; 2]);
    assert_eq!(of((NO_ON_HIT_PROPERTY, 3)), none);
    assert_eq!(of((9, 0)), none);
    assert_eq!(of((9, -1)), none);
    assert_eq!(of((NO_ON_HIT_PROPERTY, 0)), none);
}

/// The on-hit property goes through `AddProperty` as the list's do (0x007577D3): an id the list gave is refused, and the
/// load has no -1 test for it (an id of -1 with a power above 0 is added, where a list's entry of that id is not).
#[test]
fn a_template_load_refuses_an_on_hit_property_the_list_gave_and_does_not_test_it_for_minus_one() {
    let of = |on_hit| {
        let i = ItemData::of(&ItemTemplate {
            properties: vec![(1, 2), (-1, 4)],
            on_hit,
            ..plain_template()
        });
        (i.props.properties, i.props.powers)
    };
    assert_eq!(of((1, 8)), (vec![1], vec![2]));
    assert_eq!(of((-1, 8)), (vec![1, -1], vec![2, 8]));
}

/// AbilityID is read over the item's 200000 (`InitDefaults` 0x00752ECC) and a negative one made 200000 (0x007575ED,
/// 0x007575EF); any other is kept.
#[test]
fn a_template_load_gives_a_negative_ability_the_no_ability_value() {
    use crate::game::items::can_use::NO_ITEM_ABILITY;
    for (read, kept) in [(-1, NO_ITEM_ABILITY), (-7, NO_ITEM_ABILITY), (0, 0), (300, 300)] {
        let i = ItemData::of(&ItemTemplate {
            ability: read,
            ..plain_template()
        });
        assert_eq!(i.ability, kept, "AbilityID {read}");
    }
}

/// `CCItem::InitDefaults` (0x00752E90): a new item shows no property visual, its current property 200000 (0x00752FD8)
/// and its power 0 (0x00752FE2), whatever properties its template lists.
#[test]
fn init_defaults_0x00752e90_a_new_item_shows_no_property_visual() {
    let i = ItemData::of(&ItemTemplate {
        properties: vec![(1, 2)],
        ..ItemTemplate::default()
    });
    assert_eq!(
        i.property_vfx.current,
        crate::game::effects::property_vfx::NO_PROPERTY_VFX
    );
    assert_eq!(i.property_vfx.power, 0);
    assert!(i.property_vfx.effects.is_empty());
}

/// `CCItem::InitDefaults` (0x00752E90): a new item's possessor is -1 (0x00752F5C): no one holds it.
#[test]
fn init_defaults_0x00752e90_a_new_item_has_no_owner() {
    let i = ItemData::of(&ItemTemplate::default());
    assert_eq!(i.owner, OBJECT_INVALID);
}

/// `CCItem::InitDefaults` (0x00752E90): newly acquired (+0x620), made (+0x5D0), damaged (+0x5E0), the trade state (+0x5C0)
/// and infinite (+0x650) start at 0.
#[test]
fn init_defaults_0x00752e90_a_new_item_starts_with_its_flags_clear() {
    let i = ItemData::of(&ItemTemplate::default());
    assert!(!i.newly_acquired && !i.made && !i.damaged && !i.props.infinite);
    assert_eq!(i.store_mark, crate::game::store::StoreMark::Unmarked);
}

/// `CCItem::InitDefaults` (0x00752E90): Cost (+0x5A8), BaseCost (+0x5B8), InvSubgroup (+0x5BC) and RecipeID (+0x670) start
/// at 0, so a template holding none leaves them 0.
#[test]
fn init_defaults_0x00752e90_a_new_item_starts_with_its_counts_at_zero() {
    let i = ItemData::of(&ItemTemplate::default());
    assert_eq!(
        (i.value, i.base_cost, i.sub_group, i.props.crafting_recipe),
        (0, 0, 0, 0)
    );
}

/// Tables where material type 70 is materialrules row 9: a Cost multiplier of 4 and three rune slots; and the template
/// "plain" of that material and a Cost of 25.
fn material_70() -> Tables {
    let mut data = Tables::new();
    data.ints.insert((MATERIAL_TYPES, "material".into(), 70), 9);
    data.ints.insert((MATERIAL_RULES, "runecount".into(), 9), 3);
    data.floats.insert((MATERIAL_RULES, "costmultiplier".into(), 9), 4.0);
    data.items.insert(
        "plain".into(),
        ItemTemplate {
            material: 70,
            cost: 25,
            ..plain_template()
        },
    );
    data
}

/// Cost is read into the base cost (+0x5B8, 0x007578FF) and the item's Cost counted again from it (`RecalculateCost`
/// 0x0075795C): the base cost times the material's multiplier.
#[test]
fn a_template_load_counts_the_cost_from_the_templates() {
    let data = material_70();
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let id = f.make_item("plain").unwrap();
    let i = f.item(id).unwrap();
    assert_eq!(i.base_cost, 25);
    assert_eq!(i.value, 100);
}

/// MaterialType goes through `SetItemMaterialType` (0x00757558), which gives the item its material's rune slots (an item
/// whose VarTable enables runes: the slot count asks it, `rune_slot_count`).
#[test]
fn a_template_load_sizes_the_rune_slots_by_the_material() {
    let mut data = material_70();
    data.items
        .get_mut("plain")
        .unwrap()
        .locals
        .ints
        .insert(crate::game::items::runes::RUNE_ENABLED.into(), 1);
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let id = f.make_item("plain").unwrap();
    let i = f.item(id).unwrap();
    assert_eq!(i.material, 70);
    assert_eq!(i.runes, [OBJECT_INVALID; 3]);
}

/// Droppable and Stealable are read with the default 0 (0x00757875, 0x00757889): a template's item is neither.
#[test]
fn a_template_load_makes_an_item_neither_droppable_nor_stealable() {
    let data = material_70();
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let id = f.make_item("plain").unwrap();
    let i = f.item(id).unwrap();
    assert!(!i.droppable && !i.stealable);
}

/// The template's base item, ModelVariation (0x00757532), MaterialProgression (+0x50C), Heraldry (0x007575A8),
/// CraftingRecipeID (+0x670, 0x0075760F), InvSubgroup (+0x5BC, 0x00757433), Damaged (0x007578CD) and Unique (0x00757910)
/// are the item's.
#[test]
fn a_template_load_takes_the_templates_fields() {
    let i = ItemData::of(&ItemTemplate {
        base_item: 5,
        variation: 3,
        material_progress: 45,
        heraldry: 2,
        crafting_recipe: 11,
        sub_group: 4,
        damaged: true,
        unique: true,
        ..plain_template()
    });
    assert_eq!(
        (i.base_item, i.variation, i.material_progress, i.heraldry),
        (5, 3, 45, 2)
    );
    assert_eq!((i.props.crafting_recipe, i.sub_group), (11, 4));
    assert!(i.damaged && i.unique);
}

/// `CCItem::LoadTemplate` (0x00755820): no resource by the name (`Resources::Find` null, 0x00755909) answers false, so
/// `CreateFromTemplate` (0x00757F22) makes no item and CreateItemOnObject answers none and adds nothing.
#[test]
fn load_template_0x00755820_a_missing_template_makes_no_item() {
    let data = material_70();
    let mut w = World::default();
    let c = creature(&mut w);
    {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        assert_eq!(f.make_item("missing"), None);
    }
    assert_eq!(
        call(
            &mut w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("missing"), O(c), I(1), s(""), I(0), I(1)]
        ),
        [O(OBJECT_INVALID)]
    );
    assert!(w.backpack(c).is_empty());
}

/// 0x00755892-0x007558D1: a name with a three-letter extension is looked up as it is, one without has "." and the item
/// type's extension appended: "plain" and "plain.uti" load the same template.
#[test]
fn load_template_0x00755820_finds_the_template_with_or_without_its_extension() {
    let data = material_70();
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    for name in ["plain", "plain.uti"] {
        let id = f.make_item(name).unwrap();
        assert_eq!(f.world.get(id).unwrap().resref, "plain", "{name}");
        assert_eq!(f.item(id).unwrap().material, 70, "{name}");
    }
}

/// 0x00755985 / 0x00755A0C then 0x00755A45: the template found is read into the item (its ReadFields) and the load
/// answers true: the item has the template's base item, material, cost and tag.
#[test]
fn load_template_0x00755820_reads_the_templates_fields_into_the_item() {
    let data = material_70();
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let id = f.make_item("plain").unwrap();
    let i = f.item(id).unwrap();
    assert_eq!((i.base_item, i.material, i.base_cost), (2, 70, 25));
    assert_eq!(f.world.get(id).unwrap().tag, "plain");
}

/// The load is given no tag by its callers (0x00757F0F), and `CCObject::ReadFields` (0x0069AAD0) assigns only a Tag read
/// non-empty over the empty tag the object was made with (0x00699670): a template with no Tag makes an untagged item,
/// not one tagged with its resref.
#[test]
fn load_template_0x00755820_a_template_without_a_tag_leaves_the_item_untagged() {
    let mut data = material_70();
    data.items.insert(
        "untagged".into(),
        ItemTemplate {
            tag: String::new(),
            ..plain_template()
        },
    );
    let mut w = World::default();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    let id = f.make_item("untagged").unwrap();
    let o = f.world.get(id).unwrap();
    assert_eq!(o.tag, "");
    assert_eq!(o.resref, "untagged");
}

// `CCCreature::LoadEquipItemList` (0x006BCC30): a template's Equip_ItemList equipped, each entry the slot refuses put in the
// backpack, then with bReplaceInventory its ItemList loaded into the backpack.

/// A list entry naming its `.uti`, its slot (the struct type) and its set (SetNumber, -1 where it has none).
fn equip_entry(resref: &str, slot: i32, set: i32) -> TemplateItem {
    TemplateItem {
        resref: resref.into(),
        slot,
        set,
        ..TemplateItem::default()
    }
}

/// The resrefs of the items `held`, in order.
fn resrefs(w: &World, held: &[u32]) -> Vec<String> {
    held.iter().map(|i| w.get(*i).unwrap().resref.clone()).collect()
}

/// A creature (the hero, a member of the pool, where `pool`) after `LoadEquipItemList` of `equipped` and `backpack`.
fn load_equip_list(
    data: &Tables,
    equipped: Vec<TemplateItem>,
    backpack: Vec<TemplateItem>,
    replace: bool,
    pool: bool,
) -> (World, u32) {
    let mut w = World::default();
    let c = if pool { w.hero() } else { creature(&mut w) };
    let mut f = Functions::new(&mut w);
    f.data = Some(data);
    f.load_equip_item_list(c, &TemplateItems { equipped, backpack }, replace);
    (w, c)
}

/// An entry whose slot takes the item is equipped in that slot (`CCCreature::Equip` 0x006BC7F0 at 0x006BCD89), and nothing
/// goes to the backpack.
#[test]
fn load_equip_item_list_equips_each_entry_its_slot_takes() {
    let data = Tables::new();
    let (w, c) = load_equip_list(
        &data,
        vec![equip_entry("robe", SLOT_CHEST, -1), equip_entry("boots", 6, -1)],
        vec![],
        false,
        false,
    );
    let o = w.get(c).unwrap();
    assert_eq!(w.get(o.equipped[&SLOT_CHEST]).unwrap().resref, "robe");
    assert_eq!(w.get(o.equipped[&6]).unwrap().resref, "boots");
    assert!(w.backpack(c).is_empty());
}

/// An entry goes to the weapon set its SetNumber names; one with none (-1, the default read at 0x006BCD64) to the active set.
#[test]
fn load_equip_item_list_equips_in_the_entrys_set() {
    let data = Tables::new();
    let (w, c) = load_equip_list(&data, vec![equip_entry("sword", SLOT_MAIN, 1)], vec![], false, false);
    let o = w.get(c).unwrap();
    assert!(!o.equipped.contains_key(&SLOT_MAIN), "set 1 is not the active set");
    assert_eq!(w.get(o.weapon_sets[&(1, SLOT_MAIN)]).unwrap().resref, "sword");
    let (w, c) = load_equip_list(&data, vec![equip_entry("sword", SLOT_MAIN, -1)], vec![], false, false);
    let o = w.get(c).unwrap();
    assert_eq!(w.get(o.equipped[&SLOT_MAIN]).unwrap().resref, "sword");
    assert!(o.weapon_sets.is_empty());
}

/// An item whose slot does not take it (reason 0: the boots in the chest slot) is put in the backpack, not worn (0x006BCD98).
#[test]
fn load_equip_item_list_puts_an_item_its_slot_refuses_in_the_backpack() {
    let data = Tables::new();
    let (w, c) = load_equip_list(&data, vec![equip_entry("boots", SLOT_CHEST, -1)], vec![], false, false);
    assert!(w.get(c).unwrap().equipped.is_empty());
    assert_eq!(resrefs(&w, w.backpack(c)), ["boots"]);
}

/// An item the creature cannot use (reason 2, `CanUseItem` 0x006AE8B0: a damaged sword) is put in the backpack, not worn, a
/// pool member's as a native's (0x006BCDC0); the next entry is still equipped.
#[test]
fn load_equip_item_list_puts_an_item_its_creature_cannot_use_in_the_backpack() {
    let mut data = Tables::new();
    let cracked = ItemTemplate {
        damaged: true,
        ..data.items["sword"].clone()
    };
    data.items.insert("cracked".into(), cracked);
    for pool in [false, true] {
        let (w, c) = load_equip_list(
            &data,
            vec![equip_entry("cracked", SLOT_MAIN, -1), equip_entry("boots", 6, -1)],
            vec![],
            false,
            pool,
        );
        let o = w.get(c).unwrap();
        assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [6], "pool: {pool}");
        assert_eq!(resrefs(&w, w.backpack(c)), ["cracked"], "pool: {pool}");
    }
}

/// A refused item put in the backpack merges onto a stack there that takes it (`Backpack::AddItem` 0x00761940): two arrows
/// the boots' slot refuses are one stack of two.
#[test]
fn load_equip_item_list_merges_a_refused_item_onto_a_stack() {
    let data = Tables::new();
    let arrow = || TemplateItem {
        stack: Some(1),
        ..equip_entry("arrows", 6, -1)
    };
    let (w, c) = load_equip_list(&data, vec![arrow(), arrow()], vec![], false, false);
    let held = w.backpack(c);
    assert_eq!(resrefs(&w, held), ["arrows"]);
    assert_eq!(w.get(held[0]).unwrap().item.as_ref().unwrap().stack, 2);
}

/// Equip's answer is ignored (0x006BCD8E jumps past the backpack's add): an item the slot test passes and Equip refuses
/// (slot 32, whose bit is slot 0's for `CanEquipItemInSlot`'s shift, 0x006AF660, but no slot of the equipment) is neither worn
/// nor put in the backpack; the next entry is still equipped.
#[test]
fn load_equip_item_list_does_not_read_equips_answer() {
    let mut data = Tables::new();
    data.ints.insert((BITM_BASE, "equippableslots".into(), 200), 1);
    data.items.insert(
        "slab".into(),
        ItemTemplate {
            base_item: 200,
            stack: 1,
            tag: "slab".into(),
            ability: -1,
            ..Default::default()
        },
    );
    let (w, c) = load_equip_list(
        &data,
        vec![equip_entry("slab", 32, -1), equip_entry("boots", 6, -1)],
        vec![],
        false,
        false,
    );
    let o = w.get(c).unwrap();
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [6]);
    assert!(o.weapon_sets.is_empty());
    assert!(w.backpack(c).is_empty());
    // The item is deleted only where `LoadFromListEntry` fails (0x006BCD3D): this one stays, held by nothing.
    assert!(
        w.ids()
            .into_iter()
            .any(|i| w.get(i).is_some_and(|o| o.resref == "slab"))
    );
}

/// A refused entry's add is the whole `Backpack::AddItem` (0x00761940, the add under the global flag 8, at 0x006BCDAE), and
/// nothing on the way sets a flag that silences it: in a pool member's backpack `CCParty::OnItemAdded` (0x006313A0) marks
/// the item newly acquired, raises the "Items received" alert and INVENTORY_ADDED.
#[test]
fn load_equip_item_list_adds_a_refused_item_as_backpack_add_item_does() {
    let data = Tables::new();
    let (mut w, hero) = load_equip_list(&data, vec![equip_entry("boots", SLOT_CHEST, -1)], vec![], false, true);
    let pack = w.backpack(hero).to_vec();
    assert_eq!(resrefs(&w, &pack), ["boots"]);
    assert!(marked(&w, pack[0]), "newly acquired");
    assert!(
        crate::gui::interface_queues::take_items_alert(&mut w),
        "the items alert"
    );
    let mut added = 0;
    while let Some((_, q)) = w.next_given_to() {
        if q.event.kind == EVENT_INVENTORY_ADDED && q.event.objects == [pack[0]] {
            added += 1;
        }
    }
    assert!(added > 0, "INVENTORY_ADDED");
}

/// An entry whose item template does not exist makes nothing (0x006BCD35), and the next entry is still equipped.
#[test]
fn load_equip_item_list_skips_an_entry_with_no_template() {
    let data = Tables::new();
    let (w, c) = load_equip_list(
        &data,
        vec![equip_entry("nothing", SLOT_CHEST, -1), equip_entry("boots", 6, -1)],
        vec![],
        false,
        false,
    );
    let o = w.get(c).unwrap();
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [6]);
    assert!(w.backpack(c).is_empty());
}

/// The entry's fields are read over the item before the slot test (`LoadFromListEntry` 0x00753800 at 0x006BCD2C): a worn item
/// and a refused one both carry the entry's StackSize, Droppable and Stealable.
#[test]
fn load_equip_item_list_reads_the_entrys_fields_before_the_slot_test() {
    let data = Tables::new();
    let fielded = |slot| TemplateItem {
        stack: Some(3),
        droppable: Some(true),
        stealable: Some(true),
        ..equip_entry("boots", slot, -1)
    };
    let (w, c) = load_equip_list(&data, vec![fielded(6), fielded(SLOT_CHEST)], vec![], false, false);
    let worn = w.get(c).unwrap().equipped[&6];
    let carried = w.backpack(c)[0];
    for item in [worn, carried] {
        let i = w.get(item).unwrap().item.as_ref().unwrap();
        assert_eq!((i.stack, i.droppable, i.stealable), (3, true, true));
    }
}

/// With bReplaceInventory the template's ItemList is loaded into the backpack after the equipped list (0x006BCE20), behind
/// a refused item; without it the ItemList is not loaded, and a refused item still goes to the backpack.
#[test]
fn load_equip_item_list_loads_the_item_list_after_the_equipped_with_replace() {
    let data = Tables::new();
    for (replace, carried) in [(true, &["boots", "sword"][..]), (false, &["boots"][..])] {
        let (w, c) = load_equip_list(
            &data,
            vec![equip_entry("boots", SLOT_CHEST, -1)],
            vec![equip_entry("sword", 255, -1)],
            replace,
            false,
        );
        assert_eq!(resrefs(&w, w.backpack(c)), carried, "replace: {replace}");
    }
}

/// A creature with a sword in its main hand (an equip, which chooses OW: record 0, style 1), its own sound set its default,
/// active, at appearance 0 (a combat humanoid in [`Tables`]).
fn built(w: &mut World, data: &Tables) -> (u32, u32) {
    let c = creature(w);
    w.get_mut(c).unwrap().active = true;
    let made = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(sword)] = made[..] else { panic!("{made:?}") };
    call(w, data, c, EQUIP_ITEM, &[O(c), O(sword), I(0), I(-1)]);
    crate::world::creature::set_sound_set::set_sound_set(w, c, "ss_own", true);
    (c, sword)
}

fn rebuild(w: &mut World, data: &Tables, c: u32, changed: bool) {
    let mut f = Functions::new(w);
    f.data = Some(data);
    crate::game::items::equipment::build_model(&mut f, c, changed);
}

/// The weapon set record and style a creature holds (`CCCombatData` +0x1C and +0x5C).
fn record_and_style(w: &World, c: u32) -> (Option<i32>, Option<i32>) {
    let o = w.get(c).unwrap();
    (
        Some(o.creature.combat.weapon_set().id()),
        Some(o.creature.combat.weapon_style().number()),
    )
}

/// A stale record and style (none), for a rebuild to choose again or leave.
fn stale(w: &mut World, c: u32) {
    let o = w.get_mut(c).unwrap();
    o.creature
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
}

fn default_sound_set(w: &World, c: u32) -> Option<String> {
    w.get(c)
        .unwrap()
        .strings
        .get(crate::world::creature::set_sound_set::DEFAULT_SOUND_SET)
        .cloned()
}

/// 0x006BE01C to 0x006BE02C: a changed appearance whose row is the one the creature was made with takes its default sound set
/// again, stored without `default`.
#[test]
fn build_model_0x006bdc70_changed_at_the_original_row_takes_the_default_sound_set() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    w.get_mut(c).unwrap().creature.original_appearance = Some(0);
    rebuild(&mut w, &data, c, true);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_own");
    assert_eq!(default_sound_set(&w, c).as_deref(), Some("ss_own"));
}

/// 0x006BE033 to 0x006BE078: a changed appearance at another row takes that row's apr_base `Default_Sound_Set`; a row the
/// table has none for leaves the set as it was, and the default is not touched.
#[test]
fn build_model_0x006bdc70_changed_to_another_row_takes_its_default_sound_set() {
    let mut data = Tables::new();
    data.strings
        .insert((TABLE_APPEARANCE, "default_sound_set".into(), 7), "ss_other".into());
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    w.get_mut(c).unwrap().creature.original_appearance = Some(0);
    w.get_mut(c).unwrap().appearance = 7;
    rebuild(&mut w, &data, c, true);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_other");
    w.get_mut(c).unwrap().appearance = 9;
    rebuild(&mut w, &data, c, true);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_other");
    assert_eq!(default_sound_set(&w, c).as_deref(), Some("ss_own"));
}

/// 0x006BE09F to 0x006BE0F0: a changed appearance applies the creature's items' effects again, but not in the loading mode (9).
#[test]
fn build_model_0x006bdc70_changed_applies_the_effects_except_while_loading() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    // Not a humanoid, so `ReapplyGoreThreshold` leaves the sword's effects alone and only the changed branch applies them.
    w.get_mut(c).unwrap().appearance = 4;
    let mut f = Functions::new(&mut w);
    f.apply_ghost_vfx_to_item(sword);
    f.remove_all_effects_keep(sword);
    w.visuals.forget_shown();
    w.game_mode_controller.set_mode_for_test(GameMode::Loading);
    rebuild(&mut w, &data, c, true);
    assert!(w.visuals.shown().is_empty());
    w.enter_mode(GameMode::Explore);
    rebuild(&mut w, &data, c, true);
    assert_eq!(w.visuals.shown().len(), 1);
    assert_eq!(w.visuals.shown()[0].0, sword);
}

/// 0x006BE1ED, 0x006BE1F8: a changed humanoid's rebuild chooses its weapon set record and style again from its hands; one that
/// is not a humanoid keeps what it had.
#[test]
fn build_model_0x006bdc70_changed_humanoid_chooses_the_weapon_style_again() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    assert_eq!(record_and_style(&w, c), (Some(0), Some(1)));
    stale(&mut w, c);
    rebuild(&mut w, &data, c, true);
    assert_eq!(record_and_style(&w, c), (Some(0), Some(1)));
    stale(&mut w, c);
    w.get_mut(c).unwrap().appearance = 4;
    rebuild(&mut w, &data, c, true);
    assert_eq!(record_and_style(&w, c), (Some(-1), Some(0)));
}

/// 0x006BE008: an unchanged rebuild (third argument 0: an equip's, a heraldry's, a material's) makes none of the changed
/// branch's calls: the sound set and the weapon style stay as they were.
#[test]
fn build_model_0x006bdc70_unchanged_keeps_the_sound_set_and_the_style() {
    let mut data = Tables::new();
    data.strings
        .insert((TABLE_APPEARANCE, "default_sound_set".into(), 0), "ss_row".into());
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    w.get_mut(c).unwrap().creature.original_appearance = Some(3);
    stale(&mut w, c);
    rebuild(&mut w, &data, c, false);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_scripted");
    assert_eq!(record_and_style(&w, c), (Some(-1), Some(0)));
}

/// `SetItemHeraldry` (0x0065D7D0) reaches `BuildModel` unchanged through `SetAppearance`: the wearer's weapon style is not
/// chosen again by it (0x006BE008), and a humanoid wearer's hand items' effects are removed and applied again (0x006BDD7E).
/// The wearer's row is 1: row 0 is model kind 1, whose hand items are left alone (0x006BDD57).
#[test]
fn build_model_0x006bdc70_a_heraldry_change_reapplies_the_hand_items_and_chooses_no_style() {
    let mut data = Tables::new();
    data.strings.insert(
        (TABLE_APPEARANCE, "combatmodeltree".into(), 1),
        "combat_humanoid.anb".into(),
    );
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    w.get_mut(c).unwrap().appearance = 1;
    Functions::new(&mut w).apply_ghost_vfx_to_item(sword);
    w.visuals.forget_shown();
    stale(&mut w, c);
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(sword), I(2)]);
    assert_eq!(record_and_style(&w, c), (Some(-1), Some(0)));
    assert_eq!(w.visuals.shown().len(), 1);
    assert_eq!(w.visuals.shown()[0].0, sword);
}

/// `SetAppearance` (0x006C1400) takes a new gender (+0x50) as a changed appearance, so `BuildModel`'s sound set part runs
/// (0x006BE02C: the row is the original one, the default sound set again); a new race is an unchanged rebuild and keeps the set.
#[test]
fn build_model_0x006bdc70_a_gender_change_redoes_the_sound_set_and_a_race_does_not() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    call(&mut w, &data, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_scripted");
    call(&mut w, &data, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_own");
}

/// The creature's LOD class (+0x240).
fn lod_class(w: &World, c: u32) -> i32 {
    w.get(c).unwrap().lod_class
}

/// A visual effect on `c` whose picture is made (its row in engine int 2, `ApplyVisualEffect` 0x007A00A0): what
/// `StopAllEffectVisuals` (0x007A0750) stops and an apply makes again.
fn shown_visual(w: &mut World, c: u32, row: i32) {
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        id: 1,
        kind: crate::game::effects::TYPE_VISUAL_EFFECT,
        creator: c,
        engine: crate::game::effects::Arguments {
            ints: vec![0, 0, row],
            ..Default::default()
        },
        visual: crate::game::effects::Visual::Made,
        script: crate::game::effects::Arguments {
            ints: vec![row],
            ..crate::game::effects::Arguments::default()
        },
        ..Default::default()
    });
}

/// `CCCreature::SetAppearance` (0x006C1400) puts the creature in LOD class 1 on every call with its third argument 0
/// (+0x240 at 0x006C1551), changed or not: SetAppearanceType to another row and to the same, SetCreatureGender,
/// SetCreatureRacialType (the creature's own appearance, 0x0065A67E) and SetItemMaterialType of a worn item (0x00756629).
#[test]
fn set_appearance_0x006c1400_files_the_creature_under_lod_class_1_changed_or_not() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    let each = |w: &mut World, command: u16, args: &[Value]| {
        w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(w, &data, c, command, args);
        assert_eq!(
            lod_class(w, c),
            crate::rendering::model_lod_level::LOD_CLASS_LEFT,
            "command {command}"
        );
    };
    each(&mut w, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
    each(&mut w, SET_CREATURE_GENDER, &[O(c), I(2)]);
    each(&mut w, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    each(&mut w, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    // SetAppearanceType to the row it has returns before SetAppearance (0x00674C80): the class stays.
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    call(&mut w, &data, c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
    assert_eq!(lod_class(&w, c), crate::rendering::model_lod_level::LOD_CLASS_PARTY);
}

/// A new gender (+0x50) with the row the same is a changed appearance to `SetAppearance` (0x006C1475 → 0x006C147F): the stuck
/// projectiles go (0x006C15AA); a new race keeps row and gender and removes none (JZ at 0x006C1575).
#[test]
fn set_appearance_0x006c1400_a_new_gender_lets_the_stuck_projectiles_go_and_a_race_does_not() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    call(&mut w, &data, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
    assert!(!w.unstuck.contains(&c), "a race is no change");
    call(&mut w, &data, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert!(w.unstuck.contains(&c));
}

/// An unchanged `SetAppearance` (the creature's own appearance, SetItemMaterialType 0x00756629) removes no projectile and
/// stops no visual (JZ at 0x006C1575), and rebuilds the model unchanged: the sound set stays the script's.
#[test]
fn set_appearance_0x006c1400_unchanged_lets_nothing_go_and_keeps_the_sound_set() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    shown_visual(&mut w, c, 77);
    w.visuals.forget_stops();
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert!(!w.unstuck.contains(&c));
    assert!(w.visuals.stops().is_empty());
    assert!(w.get(c).unwrap().effects[0].visual.is_made());
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_scripted");
}

/// A changed appearance stops the creature's effect visuals (slot 0x8C at 0x006C15B9, `RemoveVisualEffects` 0x006A9460 →
/// `StopAllEffectVisuals` 0x007A0750), the effect kept listed and valid; the rebuild after it (`BuildModel` at 0x006C16B8)
/// applies the creature's effects again outside loading (0x006BE09F), so the visual is made again.
#[test]
fn set_appearance_0x006c1400_a_change_stops_the_visuals_and_the_rebuild_makes_them_again() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    shown_visual(&mut w, c, 77);
    w.visuals.forget_shown();
    w.visuals.forget_stops();
    call(&mut w, &data, c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
    assert_eq!(w.visuals.stops(), [(c, 1, false)]);
    let e = &w.get(c).unwrap().effects[0];
    assert!(!e.invalid && e.visual.is_made());
    assert!(w.visuals.shown().contains(&(c, 1, 77)), "{:?}", w.visuals.shown());
}

/// While loading (game mode 9) the rebuild applies no effects (0x006BE09F), so a changed appearance leaves the visual stopped.
#[test]
fn set_appearance_0x006c1400_while_loading_a_change_leaves_the_visuals_stopped() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    shown_visual(&mut w, c, 77);
    w.visuals.forget_stops();
    w.game_mode_controller.set_mode_for_test(GameMode::Loading);
    call(&mut w, &data, c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
    assert_eq!(w.visuals.stops(), [(c, 1, false)]);
    let e = &w.get(c).unwrap().effects[0];
    assert!(!e.invalid && !e.visual.is_made());
}

/// The rebuild comes last and is given the change (CALL 0x006BDC70 at 0x006C16B8): a changed appearance (a new gender at the
/// creature's original row) takes its default sound set again, and the stuck projectiles have gone with it.
#[test]
fn set_appearance_0x006c1400_rebuilds_last_with_the_change() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, _) = built(&mut w, &data);
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    call(&mut w, &data, c, SET_CREATURE_GENDER, &[O(c), I(2)]);
    assert!(w.unstuck.contains(&c));
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_own");
}

/// With its third argument set (SetItemHeraldry, PUSH 0x1 at 0x0065D87E) `SetAppearance` goes straight to `BuildModel`
/// (JZ at 0x006C1492 to 0x006C1693): no LOD class, no projectiles, no visuals stopped.
#[test]
fn set_appearance_0x006c1400_a_heraldry_change_goes_straight_to_the_rebuild() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    shown_visual(&mut w, c, 77);
    w.visuals.forget_stops();
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(sword), I(2)]);
    assert_eq!(lod_class(&w, c), crate::rendering::model_lod_level::LOD_CLASS_PARTY);
    assert!(!w.unstuck.contains(&c));
    assert!(!w.visuals.stops().iter().any(|s| s.0 == c));
}

/// The equip handlers give `SetAppearance` its third argument 1 for slots 0, 1 and 2 alone (`OnItemEquipped` 0x006C1817 to
/// 0x006C1829, `OnItemUnequipped` 0x006C1A9A to 0x006C1AAC), which goes straight to `BuildModel`; any other slot passes 0 with
/// the creature's own appearance, so the creature is filed under LOD class 1 (0x006C1551) and, unchanged, loses no
/// projectile and no visual (JZ at 0x006C1575).
#[test]
fn set_appearance_0x006c1400_an_equip_outside_the_weapon_slots_files_lod_class_1_and_a_weapon_does_not() {
    let data = Tables::new();
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    let made = call(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("boots.uti"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(boots)] = made[..] else { panic!("{made:?}") };
    shown_visual(&mut w, c, 77);
    w.visuals.forget_stops();
    let party = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    let each = |w: &mut World, command: u16, args: &[Value]| {
        w.get_mut(c).unwrap().lod_class = party;
        assert_eq!(call(w, &data, c, command, args), [I(1)], "command {command}");
        lod_class(w, c)
    };
    // The main hand, slot 0: off and on again.
    assert_eq!(each(&mut w, UNEQUIP_ITEM, &[O(c), O(sword)]), party);
    assert_eq!(each(&mut w, EQUIP_ITEM, &[O(c), O(sword), I(0), I(-1)]), party);
    // The boots, slot 6: on and off.
    let left = crate::rendering::model_lod_level::LOD_CLASS_LEFT;
    assert_eq!(each(&mut w, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]), left);
    assert_eq!(each(&mut w, UNEQUIP_ITEM, &[O(c), O(boots)]), left);
    assert!(!w.unstuck.contains(&c));
    assert!(!w.visuals.stops().iter().any(|s| s.0 == c));
}

/// A creature holding a test-table longsword (`sword`: base 2, BaseDamage 7, CombatRating 2.0) in its pack, for the hands of
/// `CCCreature::GetHandItems` (0x006A2B40).
fn with_sword(data: &Tables) -> (World, u32, u32) {
    let mut w = World::default();
    let c = creature(&mut w);
    let made = call(
        &mut w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [O(sword)] = made[..] else { panic!("{made:?}") };
    (w, c, sword)
}

/// The script's EquipItem of `item` into `slot` of weapon set `set` (-1 the active one).
fn equip_into(w: &mut World, data: &Tables, c: u32, item: u32, slot: i32, set: i32) {
    call(w, data, c, EQUIP_ITEM, &[O(c), O(item), I(slot), I(set)]);
}

/// What `CCCreature::GetHandItems` (0x006A2B40) answers for a hand, as GetWeaponBaseDamage reads it
/// (`CCCreature::GetWeaponBaseDamage` 0x006A86F0): the longsword's 7, an empty hand's 0.
fn hand_base_damage(w: &mut World, data: &Tables, c: u32, hand: i32) -> Vec<Value> {
    call(w, data, c, GET_WEAPON_BASE_DAMAGE, &[O(c), I(hand)])
}

/// `CCCreature::GetHandItems` 0x006A2B40: the main hand is the equipment's slot 0 (PUSH 0 at 0x006A2B4E) and the off hand
/// its slot 1 (PUSH 1 at 0x006A2B65), each read on its own: a weapon in one hand alone fills that hand alone.
#[test]
fn get_hand_items_0x006a2b40_reads_slot_0_as_the_main_hand_and_slot_1_as_the_off() {
    let data = Tables::new();
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_OFFHAND, -1);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(0)], "main hand empty");
    assert_eq!(hand_base_damage(&mut w, &data, c, 0), [I(7)], "off hand the sword");
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(sword)]);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, -1);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(7)], "main hand the sword");
    assert_eq!(hand_base_damage(&mut w, &data, c, 0), [I(0)], "off hand empty");
}

/// `CCCreature::GetHandItems` 0x006A2B40 reads the active weapon set's hands: `SlotItemLocation::ItemIn` 0x007F4EA0 asks set
/// -1, which `Equipment::GetItemAt` 0x00797C00 takes as the active set (0x00797C13-0x00797C1D). A weapon in the other set's
/// hand is not answered until that set is switched to, and is not once it is switched away from.
#[test]
fn get_hand_items_0x006a2b40_reads_the_active_weapon_sets_hands() {
    let data = Tables::new();
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, 1);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(0)], "set 1 not active");
    for (set, damage) in [(1, 7), (0, 0)] {
        let mut f = Functions::new(&mut w);
        f.data = Some(&data);
        switch_weapon_set(&mut f, c, set);
        assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(damage)], "set {set} active");
    }
}

/// `CCCreature::GetHandItems` 0x006A2B40 answers no item for an empty hand (-1, 0x007F4F59), so GetWeaponCombatRating
/// 0x006A8680 and its siblings find no item (TEST at 0x006A86B6) and answer their 0.
#[test]
fn get_hand_items_0x006a2b40_an_empty_hand_reads_as_no_weapon() {
    let data = Tables::new();
    let (mut w, c, _) = with_sword(&data);
    for hand in [1, 0] {
        assert_eq!(
            call(&mut w, &data, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(hand)]),
            [F(0.0)]
        );
        assert_eq!(hand_base_damage(&mut w, &data, c, hand), [I(0)]);
        assert_eq!(
            call(&mut w, &data, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(c), I(hand)]),
            [F(0.0)]
        );
    }
}

/// `CCCreature::GetWeaponCombatRating` 0x006A8680 and its siblings take `GetHandItems`' main hand for hand 1 (CMP at
/// 0x006A8698) and its off hand for any other value, not only 0.
#[test]
fn get_hand_items_0x006a2b40_hand_1_is_the_main_hand_and_any_other_the_off() {
    let data = Tables::new();
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, -1);
    assert_eq!(
        call(&mut w, &data, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(1)]),
        [F(2.0)]
    );
    for hand in [0, 2, -1] {
        assert_eq!(
            hand_base_damage(&mut w, &data, c, hand),
            [I(0)],
            "hand {hand}: the empty off hand"
        );
    }
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(sword)]);
    equip_into(&mut w, &data, c, sword, SLOT_OFFHAND, -1);
    for hand in [0, 2, -1] {
        assert_eq!(
            hand_base_damage(&mut w, &data, c, hand),
            [I(7)],
            "hand {hand}: the off hand's sword"
        );
    }
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(0)]);
}

/// The test tables with bitm_base's CombatRating of the longsword (base 2) and of the kite shield (base 6) set as given;
/// `None` leaves that base item without the cell.
fn rated(sword: Option<f32>, shield: Option<f32>) -> Tables {
    let mut data = Tables::new();
    for (base, rating) in [(2, sword), (6, shield)] {
        let key = (BITM_BASE, "combatrating".to_string(), base);
        match rating {
            Some(v) => _ = data.floats.insert(key, v),
            None => _ = data.floats.remove(&key),
        }
    }
    data
}

/// A creature with the longsword in its main hand and a kite shield in its off hand, both of the active set.
fn sword_and_shield(data: &Tables) -> (World, u32, u32) {
    let (mut w, c, sword) = with_sword(data);
    let shield = tagged(&mut w, data, c, "shield", "shield");
    equip_into(&mut w, data, c, sword, SLOT_MAIN, -1);
    equip_into(&mut w, data, c, shield, SLOT_OFFHAND, -1);
    (w, c, sword)
}

/// GetWeaponAttackRating (`ScriptCommand::GetWeaponCombatStat` 0x0066A3B0 over `CCCreature::GetWeaponCombatRating`
/// 0x006A8680) of a hand.
fn combat_rating(w: &mut World, data: &Tables, c: u32, hand: i32) -> Vec<Value> {
    call(w, data, c, GET_WEAPON_ATTACK_RATING, &[O(c), I(hand)])
}

/// `CCCreature::GetWeaponCombatRating` (0x006A8680): hand 1 (CMP at 0x006A8698) answers the main hand's weapon, equipment
/// slot 0 (`GetHandItems` 0x006A2B4E), not the off hand's.
#[test]
fn get_weapon_combat_rating_0x006a8680_hand_1_answers_the_main_hands_weapon() {
    let data = rated(Some(2.5), Some(0.5));
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(combat_rating(&mut w, &data, c, 1), [F(2.5)]);
}

/// `CCCreature::GetWeaponCombatRating` (0x006A8680): any hand but 1 (`JNZ` at 0x006A869D) answers the off hand's weapon,
/// equipment slot 1 (0x006A2B65), never the main hand's.
#[test]
fn get_weapon_combat_rating_0x006a8680_any_other_hand_answers_the_off_hands_weapon() {
    let data = rated(Some(2.5), Some(0.5));
    let (mut w, c, _) = sword_and_shield(&data);
    for hand in [0, 2, -1, 100] {
        assert_eq!(combat_rating(&mut w, &data, c, hand), [F(0.5)], "hand {hand}");
    }
}

/// `CCCreature::GetWeaponCombatRating` (0x006A8680): the answer is bitm_base's CombatRating (table 6, hash 0xA2CE7725) at
/// the weapon's base item as the table holds it (0x006A86BA-0x006A86D3); a new material, which changes the item's stats,
/// leaves it as it was.
#[test]
fn get_weapon_combat_rating_0x006a8680_answers_the_base_items_cell_as_is() {
    let data = rated(Some(3.25), None);
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, -1);
    assert_eq!(combat_rating(&mut w, &data, c, 1), [F(3.25)]);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert_eq!(combat_rating(&mut w, &data, c, 1), [F(3.25)]);
}

/// `CCCreature::GetWeaponCombatRating` (0x006A8680): an empty hand has no item (`TEST EAX, EAX` at 0x006A86B6) and answers
/// the 0.0 the function starts with (FLDZ at 0x006A8683), for hand 1 and the others alike.
#[test]
fn get_weapon_combat_rating_0x006a8680_an_empty_hand_answers_0() {
    let data = rated(Some(2.5), Some(0.5));
    let (mut w, c, _) = with_sword(&data);
    for hand in [1, 0, 2, -1] {
        assert_eq!(combat_rating(&mut w, &data, c, hand), [F(0.0)], "hand {hand}");
    }
}

/// `CCCreature::GetWeaponCombatRating` (0x006A8680): a weapon whose base item has no CombatRating cell leaves `GetFloat`'s
/// output (0x00A2CC80) at the 0.0 start: the shield in the off hand, and the sword once its cell is gone.
#[test]
fn get_weapon_combat_rating_0x006a8680_a_base_item_without_the_cell_answers_0() {
    let data = rated(Some(2.5), None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(combat_rating(&mut w, &data, c, 0), [F(0.0)]);
    assert_eq!(combat_rating(&mut w, &data, c, 1), [F(2.5)]);
    let data = rated(None, None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(combat_rating(&mut w, &data, c, 1), [F(0.0)]);
}

/// The test tables with bitm_base's BaseDamage of the longsword (base 2) and of the kite shield (base 6) set as given;
/// `None` leaves that base item without the cell.
fn damaging(sword: Option<i32>, shield: Option<i32>) -> Tables {
    let mut data = Tables::new();
    for (base, damage) in [(2, sword), (6, shield)] {
        let key = (BITM_BASE, "basedamage".to_string(), base);
        match damage {
            Some(v) => _ = data.ints.insert(key, v),
            None => _ = data.ints.remove(&key),
        }
    }
    data
}

/// `CCCreature::GetWeaponBaseDamage` (0x006A86F0): hand 1 (CMP at 0x006A870A) answers the main hand's weapon, equipment
/// slot 0 (`GetHandItems` 0x006A2B4E), not the off hand's.
#[test]
fn get_weapon_base_damage_0x006a86f0_hand_1_answers_the_main_hands_weapon() {
    let data = damaging(Some(9), Some(3));
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(9)]);
}

/// `CCCreature::GetWeaponBaseDamage` (0x006A86F0): any hand but 1 (`JNZ` at 0x006A870F) answers the off hand's weapon,
/// equipment slot 1 (0x006A2B65), never the main hand's.
#[test]
fn get_weapon_base_damage_0x006a86f0_any_other_hand_answers_the_off_hands_weapon() {
    let data = damaging(Some(9), Some(3));
    let (mut w, c, _) = sword_and_shield(&data);
    for hand in [0, 2, -1, 100] {
        assert_eq!(hand_base_damage(&mut w, &data, c, hand), [I(3)], "hand {hand}");
    }
}

/// `CCCreature::GetWeaponBaseDamage` (0x006A86F0): the answer is bitm_base's BaseDamage int (table 6, hash 0x3F1A84F6) at the
/// weapon's base item as the table holds it (0x006A872C-0x006A8759), an int: a new material, whose rules raise the
/// item's damage stat (material 2's Damage 1.1), leaves it as it was.
#[test]
fn get_weapon_base_damage_0x006a86f0_answers_the_base_items_cell_as_is() {
    let data = damaging(Some(11), None);
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, -1);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(11)]);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(11)]);
}

/// `CCCreature::GetWeaponBaseDamage` (0x006A86F0): an empty hand has no item (`TEST EAX, EAX` at 0x006A8728) and answers
/// the 0 the function starts with (0x006A86FD), for hand 1 and the others alike.
#[test]
fn get_weapon_base_damage_0x006a86f0_an_empty_hand_answers_0() {
    let data = damaging(Some(9), Some(3));
    let (mut w, c, _) = with_sword(&data);
    for hand in [1, 0, 2, -1] {
        assert_eq!(hand_base_damage(&mut w, &data, c, hand), [I(0)], "hand {hand}");
    }
}

/// `CCCreature::GetWeaponBaseDamage` (0x006A86F0): a weapon whose base item has no BaseDamage cell fails `GetInt`
/// (0x00A2CCC0, `TEST AL, AL` at 0x006A874D) and answers 0 (0x006A8751): the shield in the off hand, and the sword once its
/// cell is gone.
#[test]
fn get_weapon_base_damage_0x006a86f0_a_base_item_without_the_cell_answers_0() {
    let data = damaging(Some(9), None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(hand_base_damage(&mut w, &data, c, 0), [I(0)]);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(9)]);
    let data = damaging(None, None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(hand_base_damage(&mut w, &data, c, 1), [I(0)]);
}

/// The test tables with bitm_base's ArmourPenetration of the longsword (base 2) and of the kite shield (base 6) set as
/// given; `None` leaves that base item without the cell.
fn piercing(sword: Option<f32>, shield: Option<f32>) -> Tables {
    let mut data = Tables::new();
    for (base, penetration) in [(2, sword), (6, shield)] {
        let key = (BITM_BASE, "armourpenetration".to_string(), base);
        match penetration {
            Some(v) => _ = data.floats.insert(key, v),
            None => _ = data.floats.remove(&key),
        }
    }
    data
}

/// GetWeaponArmorPenetration (`ScriptCommand::GetWeaponCombatStat` 0x0066A3B0 over
/// `CCCreature::GetHandWeaponArmourPenetration` 0x006A87E0) of a hand, against `target`.
fn armour_penetration(w: &mut World, data: &Tables, c: u32, target: u32, hand: i32) -> Vec<Value> {
    call(w, data, c, GET_WEAPON_ARMOR_PENETRATION, &[O(c), O(target), I(hand)])
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0): hand 1 (CMP at 0x006A87F8) answers the main hand's weapon,
/// equipment slot 0 (`GetHandItems` 0x006A2B4E), not the off hand's.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_hand_1_answers_the_main_hands_weapon() {
    let data = piercing(Some(1.5), Some(0.25));
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 1), [F(1.5)]);
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0): any hand but 1 (`JNZ` at 0x006A87FD) answers the off hand's
/// weapon, equipment slot 1 (0x006A2B65), never the main hand's.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_any_other_hand_answers_the_off_hands_weapon() {
    let data = piercing(Some(1.5), Some(0.25));
    let (mut w, c, _) = sword_and_shield(&data);
    for hand in [0, 2, -1, 100] {
        assert_eq!(armour_penetration(&mut w, &data, c, c, hand), [F(0.25)], "hand {hand}");
    }
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0): the answer is bitm_base's ArmourPenetration (table 6, hash
/// 0x16731BCD) at the weapon's base item as the table holds it (0x006A881A-0x006A8849); a new material, which changes the
/// item's stats, leaves it as it was.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_answers_the_base_items_cell_as_is() {
    let data = piercing(Some(2.75), None);
    let (mut w, c, sword) = with_sword(&data);
    equip_into(&mut w, &data, c, sword, SLOT_MAIN, -1);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 1), [F(2.75)]);
    call(&mut w, &data, c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(2)]);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 1), [F(2.75)]);
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0): an empty hand has no item (`TEST EAX, EAX` at 0x006A8816) and
/// answers the 0.0 the function starts with (FLDZ at 0x006A87E3), for hand 1 and the others alike.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_an_empty_hand_answers_0() {
    let data = piercing(Some(1.5), Some(0.25));
    let (mut w, c, _) = with_sword(&data);
    for hand in [1, 0, 2, -1] {
        assert_eq!(armour_penetration(&mut w, &data, c, c, hand), [F(0.0)], "hand {hand}");
    }
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0): the output is 0.0 before `GetFloat` (0x006A8821-0x006A8829), so
/// a weapon whose base item has no ArmourPenetration cell answers 0.0: the shield in the off hand, the sword once its cell
/// is gone.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_a_base_item_without_the_cell_answers_0() {
    let data = piercing(Some(1.5), None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 0), [F(0.0)]);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 1), [F(1.5)]);
    let data = piercing(None, None);
    let (mut w, c, _) = sword_and_shield(&data);
    assert_eq!(armour_penetration(&mut w, &data, c, c, 1), [F(0.0)]);
}

/// `CCCreature::GetHandWeaponArmourPenetration` (0x006A87E0) never reads its target: the attacker itself and another
/// creature as the target answer the same, for each hand.
#[test]
fn get_hand_weapon_armour_penetration_0x006a87e0_the_target_does_not_matter() {
    let data = piercing(Some(1.5), Some(0.25));
    let (mut w, c, _) = sword_and_shield(&data);
    let other = creature(&mut w);
    for (hand, want) in [(1, 1.5), (0, 0.25)] {
        assert_eq!(armour_penetration(&mut w, &data, c, c, hand), [F(want)]);
        assert_eq!(armour_penetration(&mut w, &data, c, other, hand), [F(want)]);
    }
}

/// `ScriptCommand::GetWeaponCombatStat` (0x0066A3B0), GetWeaponArmorPenetration's case: the first object popped (0x0066A3DC)
/// is the attacker whose hand is read (`MOV ECX, ESI` at 0x0066A53F), the second (0x0066A4F7) the target that only gates:
/// an armed creature against an unarmed one answers its weapon's cell, the unarmed against the armed 0.0.
#[test]
fn get_weapon_combat_stat_0x0066a3b0_armour_penetration_reads_the_first_objects_hand() {
    let data = piercing(Some(1.5), Some(0.25));
    let (mut w, c, _) = sword_and_shield(&data);
    let other = creature(&mut w);
    assert_eq!(armour_penetration(&mut w, &data, c, other, 1), [F(1.5)]);
    assert_eq!(armour_penetration(&mut w, &data, other, c, 1), [F(0.0)]);
}

/// One of `template`, tagged `tag`, into `c`'s backpack (CreateItemOnObject).
fn tagged(w: &mut World, data: &Tables, c: u32, template: &str, tag: &str) -> u32 {
    let v = call(
        w,
        data,
        c,
        CREATE_ITEM_ON_OBJECT,
        &[r(template), O(c), I(1), s(tag), I(0), I(1)],
    );
    let [O(item)] = v[..] else { panic!("{v:?}") };
    item
}

/// GetItemPossessedBy on a creature, `CCCreature::FindItemByTag` 0x006A2E60.
fn find_by_tag(w: &mut World, data: &Tables, c: u32, tag: &str) -> Vec<Value> {
    call(w, data, c, GET_ITEM_POSSESSED_BY, &[O(c), s(tag)])
}

/// `CCCreature::FindItemByTag` 0x006A2E60: a backpack item of the tag is found (the backpack's `FindByTag` at 0x006A2E76).
#[test]
fn find_item_by_tag_0x006a2e60_finds_a_backpack_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    tagged(&mut w, &data, c, "shield", "other");
    let sword = tagged(&mut w, &data, c, "sword", "x");
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(sword)]);
}

/// `Backpack::FindByTag` 0x007613A0 answers its first match (0x0076140F): of two backpack items of the tag, the one
/// earlier in the backpack's list, wherever the list placed each as it came (`ListItemLocation::InsertItem` 0x007CAC30).
#[test]
fn find_item_by_tag_0x006a2e60_answers_the_first_in_the_backpack() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let a = tagged(&mut w, &data, c, "sword", "x");
    let b = tagged(&mut w, &data, c, "shield", "x");
    let listed = w.get(c).unwrap().inventory.clone();
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&a) && listed.contains(&b));
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(listed[0])]);
    w.get_mut(c).unwrap().inventory.reverse();
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(listed[1])]);
}

/// The backpack is searched first (0x006A2E7D skips the equipment on a find): a worn item of the tag loses to a carried one,
/// even one made after it.
#[test]
fn find_item_by_tag_0x006a2e60_searches_the_backpack_before_the_equipment() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = tagged(&mut w, &data, c, "sword", "x");
    equip_into(&mut w, &data, c, worn, SLOT_MAIN, -1);
    let carried = tagged(&mut w, &data, c, "shield", "x");
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(carried)]);
}

/// With no backpack match, the equipment's item of the tag (0x006A2E7F-0x006A2E8D).
#[test]
fn find_item_by_tag_0x006a2e60_falls_back_to_the_equipment() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = tagged(&mut w, &data, c, "sword", "x");
    equip_into(&mut w, &data, c, worn, SLOT_MAIN, -1);
    tagged(&mut w, &data, c, "shield", "other");
    assert!(!w.get(c).unwrap().inventory.contains(&worn));
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(worn)]);
}

/// The tag is compared exactly (`std::operator==` at 0x00761408): a tag differing only in case is not found, in the backpack
/// or the equipment.
#[test]
fn find_item_by_tag_0x006a2e60_compares_the_tag_case_sensitively() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let worn = tagged(&mut w, &data, c, "sword", "Key");
    equip_into(&mut w, &data, c, worn, SLOT_MAIN, -1);
    tagged(&mut w, &data, c, "shield", "Key");
    assert_eq!(find_by_tag(&mut w, &data, c, "key"), [O(OBJECT_INVALID)]);
    assert_eq!(find_by_tag(&mut w, &data, c, "KEY"), [O(OBJECT_INVALID)]);
}

/// Plot items are searched too (`FindByTag` filters nothing, 0x007613D9-0x00761420), but after every other backpack item: the
/// Inventory's iterator (`ItemIteratorHandle` 0x007641D0, `Inventory::CreateIterator` 0x00740530) walks the Backpack, then
/// the PlotItems.
#[test]
fn find_item_by_tag_0x006a2e60_finds_plot_items_after_the_rest() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    tagged(&mut w, &data, c, "sword", "x");
    tagged(&mut w, &data, c, "shield", "x");
    // The item the pack's list holds first is made the plot one, so only the Inventory's order puts it last.
    let listed = w.get(c).unwrap().inventory.clone();
    let [plot, plain] = listed[..] else {
        panic!("{listed:?}")
    };
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(plain)]);
    // Alone of its tag, the plot item is found.
    w.get_mut(plain).unwrap().tag = "other".into();
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(plot)]);
}

/// No item of the tag in the backpack or the equipment: nothing, OBJECT_INVALID to the script (FindByTag's 0, 0x0076145A).
#[test]
fn find_item_by_tag_0x006a2e60_answers_nothing_without_a_match() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(OBJECT_INVALID)]);
    let worn = tagged(&mut w, &data, c, "sword", "y");
    equip_into(&mut w, &data, c, worn, SLOT_MAIN, -1);
    tagged(&mut w, &data, c, "shield", "z");
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(OBJECT_INVALID)]);
}

/// The Inventory's iterator is made of the Backpack and the PlotItems alone (`Inventory::CreateIterator` 0x00740566, 0x00740582):
/// a copper item, the Money's (`Inventory::FindLocationFor` 0x0073F739), is never found; with the plot flag it is a PlotItems'
/// item (0x0073F714 tests the flag first) and is.
#[test]
fn find_item_by_tag_0x006a2e60_never_finds_the_moneys_copper() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let copper = tagged(&mut w, &data, c, "sword", "x");
    w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = loot::COPPER;
    assert!(w.get(c).unwrap().inventory.contains(&copper));
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(OBJECT_INVALID)]);
    w.get_mut(copper).unwrap().item.as_mut().unwrap().plot = true;
    assert_eq!(find_by_tag(&mut w, &data, c, "x"), [O(copper)]);
}

/// Fixture: an item made in `from`'s backpack put last in `holder`'s list, as its own.
fn put_in(w: &mut World, from: u32, item: u32, holder: u32) {
    w.get_mut(from).unwrap().inventory.retain(|&i| i != item);
    w.get_mut(holder).unwrap().inventory.push(item);
    w.get_mut(item).unwrap().item.as_mut().unwrap().owner = holder;
}

/// GetItemPossessedBy 0x0065CBA0: an object that is no item possessor (`GetItemPossessorById` 0x005D5C20 answers null, the
/// JZ at 0x0065CC54) answers OBJECT_INVALID: no object at all, an area, an item.
#[test]
fn get_item_possessed_by_0x0065cba0_answers_invalid_for_what_possesses_nothing() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = tagged(&mut w, &data, c, "sword", "x");
    let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
    for o in [OBJECT_INVALID, area, sword] {
        assert_eq!(
            call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(o), s("x")]),
            [O(OBJECT_INVALID)]
        );
    }
}

/// The party object's search (`CCParty::FindItemByTag` 0x0062EC80) is `Backpack::FindByTag` on its Inventory (the possessor's
/// +0x19C, the party's +0x20C): the Backpack's items, then the PlotItems', so a plot item listed first is answered after a
/// plain one of the tag, and alone of its tag is answered.
#[test]
fn get_item_possessed_by_0x0065cba0_walks_the_partys_backpack_then_its_plot_items() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let party = w.party();
    assert_eq!(w.get(party).unwrap().kind, ObjectType::Party);
    let plot = tagged(&mut w, &data, c, "sword", "x");
    let plain = tagged(&mut w, &data, c, "shield", "x");
    w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
    put_in(&mut w, c, plot, party);
    put_in(&mut w, c, plain, party);
    assert_eq!(w.get(party).unwrap().inventory, [plot, plain]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(party), s("x")]),
        [O(plain)]
    );
    w.get_mut(plain).unwrap().tag = "other".into();
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(party), s("x")]),
        [O(plot)]
    );
    // The compare is exact for the party too (0x00761408).
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(party), s("X")]),
        [O(OBJECT_INVALID)]
    );
}

/// The party's Inventory iterator has no Money (`Inventory::CreateIterator` 0x00740566, 0x00740582): a copper item the
/// party's pack holds is not found by the party object's search (0x0062EC80).
#[test]
fn get_item_possessed_by_0x0065cba0_never_finds_the_partys_copper() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let party = w.party();
    let copper = tagged(&mut w, &data, c, "sword", "x");
    w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = loot::COPPER;
    put_in(&mut w, c, copper, party);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_POSSESSED_BY, &[O(party), s("x")]),
        [O(OBJECT_INVALID)]
    );
}

/// A placeable's search (`CCPlaceable::FindItemByTag` 0x0074CFA0) and a store's (`Store::FindItemByTag` 0x007EB4E0) are
/// `Backpack::FindByTag` on their one list: the first of the tag in list order, a plot item or a copper one as any other.
#[test]
fn get_item_possessed_by_0x0065cba0_walks_a_placeables_and_a_stores_list_as_it_is() {
    let data = Tables::new();
    for kind in [ObjectType::Placeable, ObjectType::Store] {
        let mut w = World::default();
        let c = creature(&mut w);
        let holder = w.add(kind, "h", "h", w.module(), Vec3::ZERO);
        let plot = tagged(&mut w, &data, c, "sword", "x");
        let plain = tagged(&mut w, &data, c, "shield", "x");
        let copper = tagged(&mut w, &data, c, "sword", "coin");
        w.get_mut(plot).unwrap().item.as_mut().unwrap().plot = true;
        w.get_mut(copper).unwrap().item.as_mut().unwrap().base_item = loot::COPPER;
        for item in [plot, plain, copper] {
            put_in(&mut w, c, item, holder);
        }
        assert_eq!(w.get(holder).unwrap().inventory, [plot, plain, copper]);
        let find = |w: &mut World, tag: &str| call(w, &data, c, GET_ITEM_POSSESSED_BY, &[O(holder), s(tag)]);
        assert_eq!(find(&mut w, "x"), [O(plot)], "{kind:?}");
        assert_eq!(find(&mut w, "coin"), [O(copper)], "{kind:?}");
        assert_eq!(find(&mut w, "X"), [O(OBJECT_INVALID)], "{kind:?}");
    }
}

/// GetItemEquipSlot (0x00665410) pops the item alone (StackPopObject at 0x00665424) and pushes one int: what lies under
/// the item stays on the stack, under the slot.
#[test]
fn get_item_equip_slot_0x00665410_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(boots)),
            Op::Action {
                command: GET_ITEM_EQUIP_SLOT,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [I(7), I(6)]);
}

/// An item worn in the active set: the slot of the location its wearer's Equipment finds (0x0066547E, +8 read at
/// 0x00665483): the boots' 6, the sword's main hand and the shield's off hand.
#[test]
fn get_item_equip_slot_0x00665410_pushes_the_worn_items_slot() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    let sword = give(&mut w, &data, c, "sword");
    let shield = give(&mut w, &data, c, "shield");
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(sword), I(SLOT_MAIN), I(-1)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(shield), I(SLOT_OFFHAND), I(-1)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(boots)]), [I(6)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(sword)]), [I(SLOT_MAIN)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(shield)]),
        [I(SLOT_OFFHAND)]
    );
}

/// An item with no wearer (+0x4A8 of -1, JZ at 0x00665459): 255 (EDI's start at 0x0066541F), for one in the backpack,
/// one a placeable holds, and one taken off again.
#[test]
fn get_item_equip_slot_0x00665410_pushes_255_for_an_item_nobody_wears() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = give(&mut w, &data, c, "boots.uti");
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(boots)]),
        [I(SLOT_INVALID)]
    );
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    let held = give(&mut w, &data, chest, "sword");
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(held)]),
        [I(SLOT_INVALID)]
    );
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(boots), I(6), I(-1)]);
    call(&mut w, &data, c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(boots)]),
        [I(SLOT_INVALID)]
    );
}

/// An item in the stowed weapon set has no wearer (only the active set's on-equip, 0x006C16E0, sets +0x4A8): 255. Once
/// the sets are switched the roles turn: the item now in hand gives its slot, the one stowed 255.
#[test]
fn get_item_equip_slot_0x00665410_pushes_255_for_an_item_in_the_stowed_set() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let shield = give(&mut w, &data, c, "shield");
    let sword = give(&mut w, &data, c, "sword");
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(shield), I(SLOT_OFFHAND), I(-1)]);
    call(&mut w, &data, c, EQUIP_ITEM, &[O(c), O(sword), I(SLOT_MAIN), I(1)]);
    assert_eq!(w.get(c).unwrap().weapon_sets.get(&(1, SLOT_MAIN)), Some(&sword));
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(sword)]),
        [I(SLOT_INVALID)]
    );
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(shield)]),
        [I(SLOT_OFFHAND)]
    );
    call(&mut w, &data, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(sword)]), [I(SLOT_MAIN)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(shield)]),
        [I(SLOT_INVALID)]
    );
}

/// An object that is no item (GetItemById 0x005D5870 null, JZ at 0x0066544E): 255, for a creature and an id no object
/// has.
#[test]
fn get_item_equip_slot_0x00665410_pushes_255_for_an_object_that_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(c)]), [I(SLOT_INVALID)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_EQUIP_SLOT, &[O(OBJECT_INVALID)]),
        [I(SLOT_INVALID)]
    );
}

/// GetBaseItemType (0x0065E2C0) pops the item alone (StackPopObject at 0x0065E2D7) and pushes one int: what lies under
/// the item stays on the stack, under the base item.
#[test]
fn get_base_item_type_0x0065e2c0_pops_one_object_and_pushes_one_int() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, 2);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(item)),
            Op::Action {
                command: GET_BASE_ITEM_TYPE,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [I(7), I(2)]);
}

/// GetBaseItemType pushes the item's base item (the word at +0x464, MOVZX at 0x0065E2FE): the row its template gave it,
/// whatever the row (one bitm_base lacks too).
#[test]
fn get_base_item_type_0x0065e2c0_pushes_the_items_base_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    for base in [1, 2, 27, 310, 0] {
        let item = made(&mut w, base);
        assert_eq!(call(&mut w, &data, c, GET_BASE_ITEM_TYPE, &[O(item)]), [I(base)]);
    }
    // An item made from a template on the creature: its template's.
    let boots = give(&mut w, &data, c, "boots.uti");
    let want = w.get(boots).unwrap().item.as_ref().unwrap().base_item;
    assert_eq!(call(&mut w, &data, c, GET_BASE_ITEM_TYPE, &[O(boots)]), [I(want)]);
}

/// An object that is no item (GetItemById 0x005D5870 null, JZ at 0x0065E2FC): 0 (ESI cleared at 0x0065E2D5), for a
/// creature, a placeable and an id no object has.
#[test]
fn get_base_item_type_0x0065e2c0_pushes_0_for_an_object_that_is_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let p = placeable(&mut w);
    assert_eq!(call(&mut w, &data, c, GET_BASE_ITEM_TYPE, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, &data, c, GET_BASE_ITEM_TYPE, &[O(p)]), [I(0)]);
    assert_eq!(call(&mut w, &data, c, GET_BASE_ITEM_TYPE, &[O(OBJECT_INVALID)]), [I(0)]);
}

/// Fixture: the base item row GetItemAttackRating's tests give their item.
const RATING_BASE: i32 = 310;

/// Tables whose bitm_base row [`RATING_BASE`] has the CombatRating `rating` (none for `None`); a creature and an item of
/// that base item.
fn rating_fixture(rating: Option<f32>) -> (Tables, World, u32, u32) {
    let mut data = Tables::new();
    if let Some(v) = rating {
        data.floats.insert((BITM_BASE, "combatrating".into(), RATING_BASE), v);
    }
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, RATING_BASE);
    (data, w, c, item)
}

/// GetItemAttackRating (0x0065E230) pops the item alone (StackPopObject at 0x0065E24B) and pushes one float: what lies
/// under the item stays on the stack, under the rating.
#[test]
fn get_item_attack_rating_0x0065e230_pops_one_object_and_pushes_one_float() {
    let (data, mut w, c, item) = rating_fixture(Some(3.5));
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(item)),
            Op::Action {
                command: GET_ITEM_ATTACK_RATING,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [I(7), F(3.5)]);
}

/// GetItemAttackRating pushes bitm_base's (table 6) CombatRating at the item's base item row (`CRules::GetFloat` at
/// 0x0065E28C), the table's value as it is: the item's material and its properties change nothing.
#[test]
fn get_item_attack_rating_0x0065e230_pushes_the_base_items_combat_rating_alone() {
    let (data, mut w, c, item) = rating_fixture(Some(3.5));
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(item)]), [F(3.5)]);
    let i = w.get_mut(item).unwrap().item.as_mut().unwrap();
    i.material = 60;
    i.material_progress = 3;
    i.value = 999;
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(item)]), [F(3.5)]);
    // `GetFloat` is given the item's own base item as the row (MOVZX of +0x464 at 0x0065E272): an item of another row reads
    // that row, here without a cell, so 0.0.
    let other = made(&mut w, RATING_BASE + 1);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(other)]), [F(0.0)]);
}

/// A base item row with no CombatRating cell: `GetFloat` (0x00A2CC80) writes nothing, and the 0.0 the output starts at
/// (FLDZ/FSTP at 0x0065E233) is pushed.
#[test]
fn get_item_attack_rating_0x0065e230_pushes_0_where_the_row_has_no_cell() {
    let (data, mut w, c, item) = rating_fixture(None);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(item)]), [F(0.0)]);
}

/// An object that is no item (GetItemById 0x005D5870 null, JZ at 0x0065E270): 0.0, for a creature and for an id no
/// object has, even where a row of the creature's id would hold a rating.
#[test]
fn get_item_attack_rating_0x0065e230_pushes_0_for_an_object_that_is_no_item() {
    let (mut data, mut w, c, _) = rating_fixture(Some(3.5));
    data.floats.insert((BITM_BASE, "combatrating".into(), c as i32), 8.0);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(c)]), [F(0.0)]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_ATTACK_RATING, &[O(OBJECT_INVALID)]),
        [F(0.0)]
    );
}

/// Fixture: the base item row SetItemHeraldry's tests give their item.
const HERALDRY_BASE: i32 = 300;

/// An item of base item [`HERALDRY_BASE`], made with no holder, whose `EquippableSlots` is `mask`; and a creature.
fn heraldry_fixture(mask: u32) -> (Tables, World, u32, u32) {
    let mut data = Tables::new();
    data.ints
        .insert((BITM_BASE, "equippableslots".into(), HERALDRY_BASE), mask as i32);
    let mut w = World::default();
    let c = creature(&mut w);
    let item = made(&mut w, HERALDRY_BASE);
    (data, w, c, item)
}

fn held_by(w: &mut World, item: u32, holder: u32) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().owner = holder;
}

fn heraldry_of(w: &World, item: u32) -> i32 {
    w.get(item).unwrap().item.as_ref().unwrap().heraldry
}

fn slot_heraldry(w: &World, c: u32) -> [Option<u8>; crate::animation::character::APPEARANCE_SLOTS] {
    w.get(c).unwrap().creature.slot_looks.heraldry
}

/// A placeable: a holder that is no creature.
fn placeable(w: &mut World) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", OBJECT_INVALID, Vec3::ZERO)
}

/// SetItemHeraldry (0x0065D7D0) run on a stack holding only `args`: whether the machine ran it without an error.
fn run_heraldry(w: &mut World, data: &Tables, c: u32, args: &[Value]) -> bool {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: SET_ITEM_HERALDRY,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(w);
    f.data = Some(data);
    machine.run(&script, &mut f).is_ok()
}

/// SetItemHeraldry (0x0065D7D0) pops the object, then the int; a failed pop of either fails the command (0xFFFFFD81 at
/// 0x0065D7E7, from 0x0065D7E5 and 0x0065D803) before any item is touched.
#[test]
fn set_item_heraldry_0x0065d7d0_fails_on_a_failed_pop_and_touches_nothing() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    held_by(&mut w, item, c);
    let before = heraldry_of(&w, item);
    assert!(!run_heraldry(&mut w, &data, c, &[]));
    assert!(!run_heraldry(&mut w, &data, c, &[O(item)]));
    assert_eq!(heraldry_of(&w, item), before);
    assert_eq!(
        slot_heraldry(&w, c),
        [None; crate::animation::character::APPEARANCE_SLOTS]
    );
    assert!(run_heraldry(&mut w, &data, c, &[O(item), I(4)]));
    assert_eq!(heraldry_of(&w, item), 4);
}

/// An object that is no item (GetItemById null, JZ at 0x0065D81A) changes nothing, and the command succeeds (0x0065D88B).
#[test]
fn set_item_heraldry_0x0065d7d0_an_object_that_is_no_item_changes_nothing() {
    let (data, mut w, c, _) = heraldry_fixture(1 << SLOT_CHEST);
    let before = w.get(c).unwrap().creature.slot_looks;
    assert!(run_heraldry(&mut w, &data, c, &[O(c), I(4)]));
    assert!(run_heraldry(&mut w, &data, c, &[O(OBJECT_INVALID), I(4)]));
    assert_eq!(w.get(c).unwrap().creature.slot_looks, before);
}

/// The item keeps the int's low byte (MOV AL / MOV byte [EDI+0x46C], 0x0065D81C to 0x0065D820), any value, no range check.
#[test]
fn set_item_heraldry_0x0065d7d0_keeps_the_low_byte() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    for (value, want) in [
        (0x105, 5),
        (0xFF, 0xFF),
        (-1, 0xFF),
        (0, 0),
        (0x1234_5678, 0x78),
        (200, 200),
    ] {
        call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(value)]);
        assert_eq!(heraldry_of(&w, item), want, "value {value:#x}");
    }
}

/// GetItemHeraldry (0x0065D770) pops the item alone (StackPopObject at 0x0065D77B) and pushes one int: what lies under
/// the item stays on the stack, under the heraldry.
#[test]
fn get_item_heraldry_0x0065d770_pops_one_object_and_pushes_one_int() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(4)]);
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(I(7)),
            Op::Const(O(item)),
            Op::Action {
                command: GET_ITEM_HERALDRY,
                args: 1,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [I(7), I(4)]);
}

/// GetItemHeraldry pushes the item's byte at +0x46C unsigned (MOVZX at 0x0065D7A3): what SetItemHeraldry stored, the
/// low byte of the int it was given, 0 to 255.
#[test]
fn get_item_heraldry_0x0065d770_pushes_the_stored_byte_unsigned() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    for (value, want) in [
        (0, 0),
        (9, 9),
        (200, 200),
        (0xFF, 0xFF),
        (-1, 0xFF),
        (0x105, 5),
        (0x1234_5678, 0x78),
    ] {
        call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(value)]);
        assert_eq!(
            call(&mut w, &data, c, GET_ITEM_HERALDRY, &[O(item)]),
            [I(want)],
            "value {value:#x}"
        );
    }
}

/// An object that is no item (GetItemById 0x005D5870 null, JZ at 0x0065D7A1): 0 pushed (ESI cleared at 0x0065D798), for
/// a creature and for an id no object has.
#[test]
fn get_item_heraldry_0x0065d770_pushes_0_for_an_object_that_is_no_item() {
    let (data, mut w, c, _) = heraldry_fixture(1 << SLOT_CHEST);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_HERALDRY, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_HERALDRY, &[O(OBJECT_INVALID)]), [I(0)]);
}

/// The creature is the item's holder (+0x448 at 0x0065D826, GetCreatureById at 0x0065D834), not its wearer (+0x4A8): an
/// item a creature holds unequipped writes the creature's slot heraldry.
#[test]
fn set_item_heraldry_0x0065d7d0_writes_the_holders_slot_worn_or_not() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    held_by(&mut w, item, c);
    assert!(!w.get(c).unwrap().equipped.values().any(|i| *i == item));
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(9)]);
    assert_eq!(slot_heraldry(&w, c)[0], Some(9)); // the chest's appearance slot
}

/// A holder that is no creature, or none (JZ at 0x0065D83D): the item keeps the byte and no creature's slot is written.
#[test]
fn set_item_heraldry_0x0065d7d0_a_holder_that_is_no_creature_writes_only_the_item() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(9)]);
    assert_eq!(heraldry_of(&w, item), 9);
    let holder = placeable(&mut w);
    held_by(&mut w, item, holder);
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(7)]);
    assert_eq!(heraldry_of(&w, item), 7);
    assert_eq!(
        slot_heraldry(&w, c),
        [None; crate::animation::character::APPEARANCE_SLOTS]
    );
}

/// The slot written is SlotOfInventorySlot(MaskToSlot(EquippableSlots)) (0x0065D84E, 0x0065D854, 0x0065D85A), and that
/// slot alone: the chest's appearance slot 0, the main hand's 3, a mask's lowest bit first.
#[test]
fn set_item_heraldry_0x0065d7d0_writes_the_slot_of_the_items_mask_alone() {
    for (mask, slot) in [
        (1u32 << SLOT_CHEST, 0usize),
        (1 << SLOT_MAIN, 3),
        ((1 << 5) | (1 << SLOT_CHEST), 0),
    ] {
        let (data, mut w, c, item) = heraldry_fixture(mask);
        held_by(&mut w, item, c);
        call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(6)]);
        let mut want = [None; crate::animation::character::APPEARANCE_SLOTS];
        want[slot] = Some(6);
        assert_eq!(slot_heraldry(&w, c), want, "mask {mask:#x}");
    }
}

/// A combat humanoid (row 1) wearing a sword with a ghost visual, whose hand items' effects a rebuild applies again
/// (0x006BDD7E); the tables give [`HERALDRY_BASE`] the mask.
fn heraldry_humanoid(mask: u32) -> (Tables, World, u32, u32) {
    let mut data = Tables::new();
    data.strings.insert(
        (TABLE_APPEARANCE, "combatmodeltree".into(), 1),
        "combat_humanoid.anb".into(),
    );
    data.ints
        .insert((BITM_BASE, "equippableslots".into(), HERALDRY_BASE), mask as i32);
    let mut w = World::default();
    let (c, sword) = built(&mut w, &data);
    w.get_mut(c).unwrap().appearance = 1;
    Functions::new(&mut w).apply_ghost_vfx_to_item(sword);
    (data, w, c, sword)
}

/// A mask that maps to no appearance slot (none, or an inventory slot not drawn) keeps nothing (CMP AL,7 / JNC at
/// 0x00747D94), and the model is rebuilt all the same (CALL 0x006C1400 at 0x0065D885): the hand items' effects are applied
/// again.
#[test]
fn set_item_heraldry_0x0065d7d0_a_mask_with_no_drawn_slot_writes_nothing_and_still_rebuilds() {
    for mask in [0u32, 1 << 3, 1 << 9] {
        let (data, mut w, c, sword) = heraldry_humanoid(mask);
        let looks = w.get(c).unwrap().creature.slot_looks;
        let item = made(&mut w, HERALDRY_BASE);
        held_by(&mut w, item, c);
        w.visuals.forget_shown();
        call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(6)]);
        assert_eq!(w.get(c).unwrap().creature.slot_looks, looks, "mask {mask:#x}");
        assert_eq!(heraldry_of(&w, item), 6);
        assert_eq!(w.visuals.shown().len(), 1, "mask {mask:#x}");
        assert_eq!(w.visuals.shown()[0].0, sword);
    }
}

/// The rebuild of an item held, not worn, goes to `BuildModel` unchanged as a worn one's does (PUSH 0x1 at 0x0065D87E, JZ
/// at 0x006C1492): the hand items' effects applied again, no style chosen, no LOD class, no sound set, no visuals stopped,
/// no projectiles let go. A holder that is no creature rebuilds no one.
#[test]
fn set_item_heraldry_0x0065d7d0_an_unworn_items_rebuild_is_unchanged() {
    let (data, mut w, c, sword) = heraldry_humanoid(1 << SLOT_CHEST);
    shown_visual(&mut w, c, 77);
    crate::world::creature::set_sound_set::set_sound_set(&mut w, c, "ss_scripted", false);
    let item = made(&mut w, HERALDRY_BASE);
    let holder = placeable(&mut w);
    held_by(&mut w, item, holder);
    w.visuals.forget_shown();
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(2)]);
    assert!(w.visuals.shown().is_empty(), "no creature holds it");
    held_by(&mut w, item, c);
    stale(&mut w, c);
    w.visuals.forget_stops();
    w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(2)]);
    assert_eq!(w.visuals.shown().len(), 1);
    assert_eq!(w.visuals.shown()[0].0, sword);
    assert_eq!(record_and_style(&w, c), (Some(-1), Some(0)));
    assert_eq!(lod_class(&w, c), crate::rendering::model_lod_level::LOD_CLASS_PARTY);
    assert_eq!(crate::world::creature::set_sound_set::sound_set(&w, c), "ss_scripted");
    assert!(!w.visuals.stops().iter().any(|s| s.0 == c));
    assert!(!w.unstuck.contains(&c));
}

/// The command pushes nothing (no push before the RET 0x8 at 0x0065D891), whatever path it takes.
#[test]
fn set_item_heraldry_0x0065d7d0_pushes_nothing() {
    let (data, mut w, c, item) = heraldry_fixture(1 << SLOT_CHEST);
    assert!(call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(1)]).is_empty());
    held_by(&mut w, item, c);
    assert!(call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(item), I(1)]).is_empty());
    assert!(call(&mut w, &data, c, SET_ITEM_HERALDRY, &[O(OBJECT_INVALID), I(1)]).is_empty());
}

/// A creature with a sword live in the main hand, armour live in the chest, and an axe stowed in the main hand of the set
/// not `active`, which is the active set.
fn two_sets(w: &mut World, active: i32) -> (u32, u32, u32, u32) {
    let c = creature(w);
    let (sword, armour, axe) = (made(w, 2), made(w, 2), made(w, 2));
    let o = w.get_mut(c).unwrap();
    o.state.insert(crate::world::state::object::WEAPON_SET, active);
    o.equipped.insert(SLOT_MAIN, sword);
    o.equipped.insert(SLOT_CHEST, armour);
    o.weapon_sets.insert((1 - active, SLOT_MAIN), axe);
    (c, sword, armour, axe)
}

/// `Equipment::GetItemAt` (0x00797C00): a set not below the count, compared unsigned (`JC` at 0x00797C13, so -1 and any
/// negative too), is replaced by the active set (+0x10, 0x00797C18), whose live slots then answer.
#[test]
fn get_item_at_0x00797c00_a_set_not_below_the_count_is_the_active_one() {
    let mut w = World::default();
    let (c, sword, _, _) = two_sets(&mut w, 0);
    for set in [-1, -5, SETS, SETS + 7] {
        assert_eq!(in_slot(&w, c, SLOT_MAIN, set), Some(sword), "set {set}");
    }
    let (d, sword, _, _) = two_sets(&mut w, 1);
    for set in [-1, SETS] {
        assert_eq!(in_slot(&w, d, SLOT_MAIN, set), Some(sword), "set {set}");
    }
}

/// `Equipment::GetItemAt` (0x00797C00): the active set's own number (0x00797C29 not taken) answers the live slots (+0x24,
/// `ItemLocation::GetItemAt` at 0x00797C2F), any slot of them, weapon or not.
#[test]
fn get_item_at_0x00797c00_the_active_set_answers_the_live_slots() {
    let mut w = World::default();
    let (c, sword, armour, _) = two_sets(&mut w, 0);
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 0), Some(sword));
    assert_eq!(in_slot(&w, c, SLOT_CHEST, 0), Some(armour));
    let (d, sword, armour, _) = two_sets(&mut w, 1);
    assert_eq!(in_slot(&w, d, SLOT_MAIN, 1), Some(sword));
    assert_eq!(in_slot(&w, d, SLOT_CHEST, 1), Some(armour));
}

/// `Equipment::GetItemAt` (0x00797C00): a set below the count that is not the active one answers its own storage
/// (+0x48 + set * 0x20, `SlotItemLocation::ItemIn` at 0x00797C5E) for the slot: its stowed weapon, not the live one.
#[test]
fn get_item_at_0x00797c00_a_set_not_active_answers_its_own_weapon() {
    let mut w = World::default();
    let (c, _, _, axe) = two_sets(&mut w, 0);
    assert_eq!(in_slot(&w, c, SLOT_MAIN, 1), Some(axe));
    let (d, _, _, axe) = two_sets(&mut w, 1);
    assert_eq!(in_slot(&w, d, SLOT_MAIN, 0), Some(axe));
}

/// `Equipment::GetItemAt` (0x00797C00): a set not active holds the three weapon slots alone (`EquipmentSet` 0x0080D390),
/// so any other slot of it answers nothing, though the live slot holds armour.
#[test]
fn get_item_at_0x00797c00_a_set_not_active_has_no_slot_but_the_weapons() {
    let mut w = World::default();
    let (c, _, armour, _) = two_sets(&mut w, 0);
    assert!(!WEAPON_SLOTS.contains(&SLOT_CHEST));
    assert_eq!(in_slot(&w, c, SLOT_CHEST, 0), Some(armour));
    assert_eq!(in_slot(&w, c, SLOT_CHEST, 1), None);
}

/// `Equipment::GetItemAt` (0x00797C00): an empty slot answers no item, in the active set and in another.
#[test]
fn get_item_at_0x00797c00_an_empty_slot_is_no_item() {
    let mut w = World::default();
    let (c, _, _, _) = two_sets(&mut w, 0);
    assert_eq!(in_slot(&w, c, SLOT_OFFHAND, 0), None);
    assert_eq!(in_slot(&w, c, SLOT_OFFHAND, 1), None);
    assert_eq!(in_slot(&w, c, SLOT_RANGEDAMMO, -1), None);
}

/// `GETITEMINEQUIPSLOT` (0x00669C70) asks `Equipment::GetItemAt` (0x00797C00, through slot 0x48 at 0x00669D99) with the
/// script's set: armour asked of a stowed set is none, of the active set (or -1) the armour worn.
#[test]
fn get_item_at_0x00797c00_get_item_in_equip_slot_asks_a_stowed_set_its_own_slots() {
    let mut w = World::default();
    let (c, _, armour, axe) = two_sets(&mut w, 0);
    let f = Functions::new(&mut w);
    assert_eq!(f.item_in_equip_slot(c, SLOT_CHEST, 1), OBJECT_INVALID);
    assert_eq!(f.item_in_equip_slot(c, SLOT_CHEST, 0), armour);
    assert_eq!(f.item_in_equip_slot(c, SLOT_CHEST, -1), armour);
    assert_eq!(f.item_in_equip_slot(c, SLOT_MAIN, 1), axe);
}

/// Sets `item`'s rune slots (the exe's +0x4BC) to `runes`.
fn with_runes(w: &mut World, item: u32, runes: &[u32]) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().runes = runes.to_vec();
}

/// `ScriptCommand::GETITEMSUBITEMS` 0x00670BE0: for an item, an object[] (type 0x43, `ScriptArray::ScriptArray`
/// 0x00A2E490 at 0x00A2E4B9) of the ids in its rune slots (+0x4BC, 0x00670C44), in slot order.
#[test]
fn get_item_sub_items_0x00670be0_lists_the_item_runes_in_slot_order() {
    let data = Tables::new();
    let (mut w, c, sword, arrows) = sword_and_arrows(&data, 40);
    with_runes(&mut w, sword, &[arrows, c]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_SUB_ITEMS, &[O(sword)]),
        [Value::array(0x43, vec![O(arrows), O(c)])]
    );
    with_runes(&mut w, sword, &[]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_SUB_ITEMS, &[O(sword)]),
        [Value::array(0x43, vec![])]
    );
}

/// `ScriptCommand::GETITEMSUBITEMS` 0x00670BE0: the vector is copied whole (0x00A2E4F7), so an empty slot stays in the
/// array at its index as OBJECT_INVALID.
#[test]
fn get_item_sub_items_0x00670be0_keeps_an_empty_slot_as_object_invalid() {
    let data = Tables::new();
    let (mut w, c, sword, arrows) = sword_and_arrows(&data, 40);
    with_runes(&mut w, sword, &[OBJECT_INVALID, arrows, OBJECT_INVALID]);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_SUB_ITEMS, &[O(sword)]),
        [Value::array(
            0x43,
            vec![O(OBJECT_INVALID), O(arrows), O(OBJECT_INVALID)]
        )]
    );
}

/// `ScriptCommand::GETITEMSUBITEMS` 0x00670BE0: what `GetItemById` 0x005D5870 does not answer (JZ at 0x00670C42) gives
/// an empty object[] (the empty vector at 0x00670CB1, wrapped as type 0x43).
#[test]
fn get_item_sub_items_0x00670be0_answers_an_empty_object_array_for_no_item() {
    let data = Tables::new();
    let (mut w, c, _, _) = sword_and_arrows(&data, 40);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, &data, c, GET_ITEM_SUB_ITEMS, &[O(o)]),
            [Value::array(0x43, vec![])]
        );
    }
}

/// `ScriptCommand::GETITEMSUBITEMS` 0x00670BE0: one object popped (0x00670C0F), one array pushed (0x00670C86); the value
/// under the argument stays, and the item's runes are left as they were.
#[test]
fn get_item_sub_items_0x00670be0_pops_one_object_and_pushes_one_array() {
    let data = Tables::new();
    let (mut w, c, sword, arrows) = sword_and_arrows(&data, 40);
    with_runes(&mut w, sword, &[arrows]);
    assert_eq!(
        call_over(&mut w, &data, c, GET_ITEM_SUB_ITEMS, Some(I(77)), &[O(sword)]),
        [I(77), Value::array(0x43, vec![O(arrows)])]
    );
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().runes, [arrows]);
}

/// An effect of `kind` with `id`, put straight into `o`'s effect record (the exe's +0x158 for an item).
fn put_effect(w: &mut World, o: u32, id: i32, kind: i32) {
    w.get_mut(o).unwrap().effects.push(crate::game::effects::EffectData {
        id,
        kind,
        ..Default::default()
    });
}

/// `ScriptCommand::GETITEMVFXS` 0x00673BE0: for an item, an int[] (type 0x40, `ScriptArray::ScriptArray` 0x00A2E3E0 at
/// 0x00A2E409) of its record's type-4 effects' ids (+0x20, 0x00673CA4), in the record's order (0x00673C84..0x00673CC0).
#[test]
fn get_item_vfxs_0x00673be0_lists_the_visual_effect_ids_in_record_order() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    for id in [30, 10, 20] {
        put_effect(&mut w, boots, id, crate::game::effects::TYPE_VISUAL_EFFECT);
    }
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]),
        [Value::array(0x40, vec![I(30), I(10), I(20)])]
    );
}

/// `ScriptCommand::GETITEMVFXS` 0x00673BE0: an effect of any type but 4 (`CMP [EAX+0x24],4 / JNZ` at 0x00673C9E) is left out.
#[test]
fn get_item_vfxs_0x00673be0_leaves_out_effects_of_other_types() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    put_effect(&mut w, boots, 1, 2);
    put_effect(&mut w, boots, 2, crate::game::effects::TYPE_VISUAL_EFFECT);
    put_effect(&mut w, boots, 3, 5);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]),
        [Value::array(0x40, vec![I(2)])]
    );
    let plain = backpack_boots(&mut w, &data, c);
    put_effect(&mut w, plain, 4, 2);
    assert_eq!(
        call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(plain)]),
        [Value::array(0x40, vec![])]
    );
}

/// `ScriptCommand::GETITEMVFXS` 0x00673BE0: what `GetItemById` 0x005D5870 does not answer (JZ at 0x00673C5E) gives an empty
/// int[], whatever visual effects it holds: a creature, an area, OBJECT_INVALID.
#[test]
fn get_item_vfxs_0x00673be0_answers_an_empty_int_array_for_no_item() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    put_effect(&mut w, c, 9, crate::game::effects::TYPE_VISUAL_EFFECT);
    let area = w.get(c).unwrap().area;
    for o in [c, area, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(o)]),
            [Value::array(0x40, vec![])]
        );
    }
}

/// `ScriptCommand::GETITEMVFXS` 0x00673BE0: one object popped (0x00673C22), one array pushed (0x00673D05): the value under
/// the argument stays.
#[test]
fn get_item_vfxs_0x00673be0_pops_one_object_and_pushes_one_array() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    put_effect(&mut w, boots, 5, crate::game::effects::TYPE_VISUAL_EFFECT);
    assert_eq!(
        call_over(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, Some(I(77)), &[O(boots)]),
        [I(77), Value::array(0x40, vec![I(5)])]
    );
}

/// `ScriptCommand::GETITEMVFXS` 0x00673BE0: the record is copied (0x00673C74) and only read: the item's effects are as they
/// were, and a second call answers the same.
#[test]
fn get_item_vfxs_0x00673be0_leaves_the_items_effects_as_they_were() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let boots = backpack_boots(&mut w, &data, c);
    put_effect(&mut w, boots, 5, crate::game::effects::TYPE_VISUAL_EFFECT);
    put_effect(&mut w, boots, 6, 2);
    let before = w.get(boots).unwrap().effects.clone();
    let first = call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]);
    assert_eq!(w.get(boots).unwrap().effects, before);
    assert_eq!(call(&mut w, &data, c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]), first);
}

/// CreateItemOnObject `resref` on `to`:`count`, `tag`, bSuppressNotification and bDroppable as given; what it left.
fn create_on(w: &mut World, data: &Tables, to: u32, resref: &str, count: i32, tag: &str, droppable: i32) -> Vec<Value> {
    call(
        w,
        data,
        to,
        CREATE_ITEM_ON_OBJECT,
        &[r(resref), O(to), I(count), s(tag), I(0), I(droppable)],
    )
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: six arguments popped (resource 0x00673690, object 0x006736A4, count
/// 0x006736C1, tag 0x006736EC, bSuppressNotification 0x00673739, bDroppable 0x0067375B), one object pushed (0x006738B9):
/// the value under the arguments stays.
#[test]
fn create_item_on_object_0x00673630_pops_six_arguments_and_pushes_one_object() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let v = call_over(
        &mut w,
        &data,
        c,
        CREATE_ITEM_ON_OBJECT,
        Some(I(77)),
        &[r("sword"), O(c), I(1), s(""), I(0), I(1)],
    );
    let [I(77), O(sword)] = v[..] else { panic!("{v:?}") };
    assert_eq!(w.backpack(c), [sword]);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: a count of 0 or less (JLE at 0x00673777) makes nothing and pushes the -1
/// EBX was loaded with (0x00673767).
#[test]
fn create_item_on_object_0x00673630_makes_nothing_for_a_count_of_0_or_less() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    for count in [0, -1] {
        assert_eq!(create_on(&mut w, &data, c, "sword", count, "", 1), [O(OBJECT_INVALID)]);
    }
    assert!(w.backpack(c).is_empty());
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: a target `GetItemPossessorById` 0x005D5C20 does not answer (JZ at
/// 0x00673791): an area, an item, OBJECT_INVALID; nothing made, OBJECT_INVALID pushed.
#[test]
fn create_item_on_object_0x00673630_makes_nothing_on_what_is_no_item_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let [O(sword)] = create_on(&mut w, &data, c, "sword", 1, "", 1)[..] else {
        panic!()
    };
    let area = w.get(c).unwrap().area;
    for to in [area, sword, OBJECT_INVALID] {
        assert_eq!(create_on(&mut w, &data, to, "sword", 1, "", 1), [O(OBJECT_INVALID)]);
    }
    assert_eq!(w.backpack(c), [sword]);
    assert!(w.get(area).unwrap().inventory.is_empty());
}

/// The item CreateItemOnObject made on `to`, held by `to`: what `GetItemPossessorById` 0x005D5C20 answered for it.
fn made_on(w: &mut World, data: &Tables, to: u32) -> u32 {
    let made = create_on(w, data, to, "sword", 1, "x", 1);
    let [O(item)] = made[..] else { panic!("{made:?}") };
    item
}

/// `CClientExoApp::GetItemPossessorById` 0x005D5C20: an id the object array does not answer (`GetGameObject` 0x00A58190
/// failing, JNZ at 0x005D5C43, or its object null, JZ at 0x005D5C4A) has no possessor: OBJECT_INVALID and an id no object
/// was given are handed nothing by CreateItemOnObject, and hold nothing CountItemsByTag sees.
#[test]
fn get_item_possessor_by_id_0x005d5c20_answers_none_for_an_id_with_no_object() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let unused = 0x7FFF_0000;
    assert!(w.get(unused).is_none());
    for id in [OBJECT_INVALID, unused] {
        assert_eq!(create_on(&mut w, &data, id, "sword", 1, "x", 1), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(id), s("x")]), [I(0)]);
    }
}

/// `CClientExoApp::GetItemPossessorById` 0x005D5C20: a creature answers its possessor (its slot +0x34, CALL EDX at
/// 0x005D5C51): an item made on it is its own and is counted.
#[test]
fn get_item_possessor_by_id_0x005d5c20_answers_a_creatures_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = made_on(&mut w, &data, c);
    assert_ne!(sword, OBJECT_INVALID);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, c);
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("x")]), [I(1)]);
}

/// `CClientExoApp::GetItemPossessorById` 0x005D5C20: a placeable and a store answer their possessor (slot +0x34 at
/// 0x005D5C51): an item made on either is held by it, and MoveItem takes it from one into the other.
#[test]
fn get_item_possessor_by_id_0x005d5c20_answers_a_placeables_and_a_stores_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = placeable(&mut w);
    let store = w.add(ObjectType::Store, "st", "st", w.module(), Vec3::ZERO);
    let sword = made_on(&mut w, &data, chest);
    assert_ne!(sword, OBJECT_INVALID);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, chest);
    let other = made_on(&mut w, &data, store);
    assert_ne!(other, OBJECT_INVALID);
    assert_eq!(w.get(other).unwrap().item.as_ref().unwrap().owner, store);
    call(&mut w, &data, c, MOVE_ITEM, &[O(chest), O(store), O(sword)]);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, store);
}

/// `CClientExoApp::GetItemPossessorById` 0x005D5C20: the party object answers its possessor (its slot +0x34, the party's
/// +0x70 built at 0x0063A41E): an item made on the party is the party's.
#[test]
fn get_item_possessor_by_id_0x005d5c20_answers_the_partys_possessor() {
    let data = Tables::new();
    let mut w = World::default();
    creature(&mut w);
    let party = w.party();
    assert_eq!(w.get(party).unwrap().kind, ObjectType::Party);
    let sword = made_on(&mut w, &data, party);
    assert_ne!(sword, OBJECT_INVALID);
    assert_eq!(w.get(sword).unwrap().item.as_ref().unwrap().owner, party);
}

/// `CClientExoApp::GetItemPossessorById` 0x005D5C20: an object of any other kind answers null from its slot +0x34: an
/// area, an item, a waypoint and a trigger are made nothing and hold nothing counted.
#[test]
fn get_item_possessor_by_id_0x005d5c20_answers_none_for_an_area_an_item_and_the_rest() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = made_on(&mut w, &data, c);
    let area = w.get(c).unwrap().area;
    let waypoint = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    let trigger = w.add(ObjectType::Trigger, "tr", "tr", area, Vec3::ZERO);
    for o in [area, sword, waypoint, trigger] {
        assert_eq!(create_on(&mut w, &data, o, "sword", 1, "y", 1), [O(OBJECT_INVALID)]);
        assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(o), s("x")]), [I(0)]);
    }
    assert_eq!(w.backpack(c), [sword]);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: a resource with no template (`CreateItemsFromTemplate` 0x007595A0 false,
/// JZ at 0x006737DB) makes nothing, pushes OBJECT_INVALID and leaves the inventory flags as they were.
#[test]
fn create_item_on_object_0x00673630_makes_nothing_for_a_resource_with_no_template() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = placeable(&mut w);
    assert_eq!(create_on(&mut w, &data, c, "nosuchitem", 3, "", 1), [O(OBJECT_INVALID)]);
    assert_eq!(
        create_on(&mut w, &data, chest, "nosuchitem", 3, "", 1),
        [O(OBJECT_INVALID)]
    );
    assert!(w.backpack(c).is_empty());
    assert!(
        !w.get(chest).unwrap().state.contains_key("interactive"),
        "the chest not made interactive"
    );
    assert_eq!(w.inventory_flags, 0);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: an item that does not stack is made `count` times
/// (`CreateItemsFromTemplate` 0x007595A0, 0x007596C3..0x00759719), every one moved into the target.
#[test]
fn create_item_on_object_0x00673630_makes_count_items_that_do_not_stack() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let [O(last)] = create_on(&mut w, &data, c, "sword", 3, "", 1)[..] else {
        panic!()
    };
    assert_eq!(w.backpack(c).len(), 3);
    assert!(w.backpack(c).contains(&last));
    assert_eq!(call(&mut w, &data, c, COUNT_ITEMS_BY_TAG, &[O(c), s("sword")]), [I(3)]);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: an item that stacks is made as full stacks of its StackSize (99 for the
/// arrows here), the last holding the rest (0x007595A0, 0x0075963A).
#[test]
fn create_item_on_object_0x00673630_splits_a_stacking_item_into_full_stacks() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    create_on(&mut w, &data, c, "arrows", 150, "", 1);
    let mut stacks: Vec<i32> = w
        .backpack(c)
        .iter()
        .map(|&i| w.get(i).unwrap().item.as_ref().unwrap().stack)
        .collect();
    stacks.sort_unstable();
    assert_eq!(stacks, [51, 99]);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: the tag is `CreateFromTemplate`'s (0x007595A0), given to every item made.
#[test]
fn create_item_on_object_0x00673630_tags_every_item_made() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    create_on(&mut w, &data, c, "sword", 2, "blade", 1);
    let items = w.backpack(c).to_vec();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|&i| &*w.get(i).unwrap().tag == "blade"));
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: every item made gets bDroppable != 0 (SETNZ BL at 0x00673801) in its
/// +0x4B0 (0x0067380B), before the move.
#[test]
fn create_item_on_object_0x00673630_sets_every_item_droppable_as_asked() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    create_on(&mut w, &data, c, "sword", 2, "kept", 0);
    create_on(&mut w, &data, c, "sword", 2, "loose", 5);
    for i in w.backpack(c).to_vec() {
        let tag = w.get(i).unwrap().tag.to_string();
        let want = I(i32::from(tag == "loose"));
        assert_eq!(call(&mut w, &data, c, IS_ITEM_DROPPABLE, &[O(i)]), [want], "{tag}");
    }
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: the object pushed is the made list's back (`VectorBackOrDefault`
/// 0x0066DF50 at 0x0067385E): for 150 arrows the second stack, of 51, not the first of 99.
#[test]
fn create_item_on_object_0x00673630_pushes_the_last_item_made() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let [O(last)] = create_on(&mut w, &data, c, "arrows", 150, "", 1)[..] else {
        panic!()
    };
    assert_eq!(call(&mut w, &data, c, GET_ITEM_STACK_SIZE, &[O(last)]), [I(51)]);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: a target whose placeable cast (slot 0x24, `CALL EAX` at 0x0067388C) is
/// not null is made interactive (`SetObjectInteractive(1)` 0x0069BA70 at 0x00673896); a creature is not.
#[test]
fn create_item_on_object_0x00673630_makes_a_placeable_target_interactive() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    let chest = placeable(&mut w);
    w.get_mut(chest).unwrap().state.insert("interactive", 0);
    let [O(sword)] = create_on(&mut w, &data, chest, "sword", 1, "", 1)[..] else {
        panic!()
    };
    assert_eq!(w.backpack(chest), [sword]);
    assert_eq!(w.get(chest).unwrap().state["interactive"], 1);
    create_on(&mut w, &data, c, "sword", 1, "", 1);
    assert!(!w.get(c).unwrap().state.contains_key("interactive"));
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: g_inventoryFlags is saved (0x0067382F), OR'd with 0x10 or 0x14
/// (0x00673833) and put back as it was (0x0067389B): a bit set before stays, neither 0x10 nor 0x4 is left set.
#[test]
fn create_item_on_object_0x00673630_restores_the_inventory_flags() {
    let data = Tables::new();
    let mut w = World::default();
    let c = creature(&mut w);
    w.inventory_flags = NO_WRAPPER_CHECK;
    for suppress in [0, 1] {
        call(
            &mut w,
            &data,
            c,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(c), I(1), s(""), I(suppress), I(1)],
        );
        assert_eq!(w.inventory_flags, NO_WRAPPER_CHECK);
    }
    assert_eq!(w.backpack(c).len(), 2);
}

/// `ScriptCommand::CREATEITEMONOBJECT` 0x00673630: bSuppressNotification adds 0x4 (`NO_ALERT`) to the 0x10 (0x0067381F..
/// 0x00673821): the party's "Items received" alert is kept back for it alone.
#[test]
fn create_item_on_object_0x00673630_suppresses_the_alert_with_the_flag_0x4() {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    for (suppress, alert) in [(1, false), (0, true)] {
        call(
            &mut w,
            &data,
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r("sword"), O(hero), I(1), s(""), I(suppress), I(1)],
        );
        assert_eq!(
            crate::gui::interface_queues::take_items_alert(&mut w),
            alert,
            "suppress {suppress}"
        );
    }
}

/// An item with its own values, in the module.
fn plain_item(w: &mut World) -> u32 {
    let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    w.get_mut(i).unwrap().item = Some(ItemData::of(&Default::default()));
    i
}

/// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x128: an item's droppable byte (+0x4B0) is whether the int is not 0
/// (`SETNZ` at 0x0066C0DB).
#[test]
fn set_object_property_0x0066be50_item_droppable_is_a_flag() {
    use crate::scripting::commands::names::SET_ITEM_DROPPABLE;
    let mut w = World::default();
    let i = plain_item(&mut w);
    for (n, droppable) in [(5, true), (0, false), (-1, true)] {
        crate::test_support::call(&mut w, i, SET_ITEM_DROPPABLE, &[O(i), I(n)]);
        assert_eq!(w.get(i).unwrap().item.as_ref().unwrap().droppable, droppable, "{n}");
    }
}

/// Case 0x285 into `CCItem::SetDamaged` (0x00753250): an item worn (+0x4A8 not -1, `JNZ` at 0x0075325A) is left as it is.
#[test]
fn set_object_property_0x0066be50_item_damaged_leaves_a_worn_item() {
    use crate::scripting::commands::names::SET_ITEM_DAMAGED;
    let mut w = World::default();
    let i = plain_item(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    w.get_mut(i).unwrap().item.as_mut().unwrap().owner = c;
    w.get_mut(c).unwrap().equipped.insert(0, i);
    crate::test_support::call(&mut w, c, SET_ITEM_DAMAGED, &[O(i), I(1)]);
    assert!(!w.get(i).unwrap().item.as_ref().unwrap().damaged);
}

/// The object's valid innate effects of type 2, the interactive marker (`AddInteractiveEffect` 0x0069B900 adds one,
/// `RemoveInnateType2Effects` 0x0069B830 ends them).
fn interactive_markers(w: &World, o: u32) -> usize {
    let innate = crate::game::effects::DURATION_INNATE;
    let marker = crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
    let listed = &w.get(o).unwrap().effects;
    listed
        .iter()
        .filter(|e| e.kind == marker && e.duration_type == innate && !e.invalid)
        .count()
}

/// A stale interactive marker: an innate effect of type 2 listed with no visual made.
fn stale_marker() -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id: 9001,
        kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    }
}

/// Whether the chest's slot 0x94 answers that it shows the marker (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940).
fn chest_shows(w: &World, data: &Tables, chest: u32) -> bool {
    crate::world::objects::placeables::placeable_should_show_interactive_effect(w, Some(data), chest)
}

/// The store's last call is `CCObject::SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00638E85), the whole function: after
/// the byte the chest's slot 0x94 is asked, and the marker is added where it answers yes (`AddInteractiveEffect` 0x0069B900)
/// and its innate type 2 effects ended where it answers no (`RemoveInnateType2Effects` 0x0069B830). So after the store
/// the chest carries the marker exactly where its slot says so, whether it carried one before or not.
#[test]
fn store_party_inventory_0x00638d10_leaves_the_chests_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, hero, chest) = store_party_fixture();
        give(&mut w, &data, hero, "sword");
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}

/// StoreFollowerInventory ends the same way (`SetObjectInteractive(1)` 0x0069BA70 on the chest).
#[test]
fn store_follower_inventory_leaves_the_chests_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, hero, chest) = store_party_fixture();
        let follower = creature(&mut w);
        give(&mut w, &data, follower, "sword");
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        call(&mut w, &data, hero, STORE_FOLLOWER_INVENTORY, &[O(follower), O(chest)]);
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}

/// CreateItemOnObject onto a placeable ends in `SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00673896): the chest
/// given items carries the marker exactly where its slot 0x94 says so.
#[test]
fn create_item_on_object_leaves_a_placeables_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, _, chest) = store_party_fixture();
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        give(&mut w, &data, chest, "sword");
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}
