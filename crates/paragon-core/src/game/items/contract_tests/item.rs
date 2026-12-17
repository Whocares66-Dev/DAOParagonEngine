//! The items' requirements: the item itself. What an item is made of when a template makes it
//! (`CCItem::CreateFromTemplate` 0x00757EB0, `CreateItemsFromTemplate` 0x007595A0, `LoadTemplate` 0x00755820,
//! `InitDefaults` 0x00752E90, the list readers of a creature's, a placeable's and a store's items), the item's flags,
//! stacks and heraldry as the item script commands read and write them, its stat (`ForScript_GetItemStat` 0x00753CE0),
//! its material, runes and cost (`SetMaterialType` 0x00756540, `AttachRuneToItemMessage` 0x00759B00, `RecalculateCost`
//! 0x00755430), its properties and their visuals (`ApplyProperty` 0x00759190, `RemoveProperty` 0x007562E0,
//! `BuildOnHitEvents` 0x00757FC0, `ApplyPropertyVfx` 0x00758FD0), and its save and load (`SaveToStruct` 0x00754020,
//! `LoadFromStruct` 0x00758340, `Inventory::Load` 0x00740790). One mechanism a file; each builds its world through
//! [`Bench`] (the area's one set-up, items/contract_tests.rs) and every fixture is in the `// Fixtures` section below.
//!
//! The components (a closed list), what is lodged here and the open list are the head's (items/contract_tests.rs);
//! a test that states Paragon's own side of an open item names it by its number there (E2, I2, ...).

use crate::tables::materialrules;
use std::collections::HashMap;
use std::sync::Arc;

use super::Bench;
use super::Tables;
use crate::game::items::{BITM_BASE, ItemData, ItemTemplate, MATERIAL_TYPES, TemplateItem};
use crate::math::Vec3;
use crate::scripting::commands::names::{CREATE_ITEM_ON_OBJECT, GET_ITEM_VALUE};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

mod flags;
mod make;
mod properties;
mod runes;
mod saved;
mod stats;

// Fixtures

/// bitm_base's rows in the test tables (items/tests.rs): a longsword, a greatsword, and the arrows that stack to 99.
const LONGSWORD: i32 = 2;
const GREATSWORD: i32 = 5;
const ARROWS_BASE: i32 = 27;
/// A base item row the tables give no row to: what a rune is made of (`ItemData::of` over a default template).
const RUNE_BASE: i32 = 102;
/// The most arrows one stack holds (bitm_base's StackSize of row 27).
const STACK_SIZE: i32 = 99;
/// The stack the "quiver" template's own `.uti` gives its arrows.
const QUIVER_STACK: i32 = 20;
/// The equipment slots the tests use (script.ldf's `INVENTORY_SLOT_*`), and the slot number that lets the item choose.
const MAIN: i32 = 0;
const CHEST: i32 = 4;
const BOOTS_SLOT: i32 = 6;
const CHOOSE: i32 = 255;
/// The active weapon set of a creature that has never switched, and "the active set" as an equip names it.
const ACTIVE: i32 = -1;
/// The material types of the test tables: leather (materialtypes' Material 2, the boots' and the sword's) and the type
/// the "plain" template is made of, whose materialrules row 9 has a cost multiplier of 4 and three rune slots.
const LEATHER: i32 = 60;
/// What the boots' armour is for leather: itemstats 0.75 times materialrules 1.2.
const LEATHER_BOOTS_ARMOUR: f32 = 0.9;
const PLAIN_MATERIAL: i32 = 70;
const PLAIN_RULE: i32 = 9;
const PLAIN_MULTIPLIER: f32 = 4.0;
const PLAIN_RUNE_SLOTS: usize = 3;
/// The cost the "plain" template gives, and what the count makes of it with that multiplier.
const PLAIN_COST: i32 = 25;
const PLAIN_VALUE: i32 = 100;
/// The id no object has.
const ABSENT_ID: u32 = 0x7FFF_0000;
/// The event the exe queues for an item that enters an owner (script.ldf's `EVENT_TYPE_INVENTORY_ADDED`).
const ADDED: i32 = 6;
/// What a script reads of an object that is no item: the int 0 and the float 0.0 its getters answer.
const NO_INT: Value = I(0);
const NO_FLOAT: Value = F(0.0);

/// A world with the hero, an area, the equip bench's tables, and the templates this group's tests make: "quiver"
/// (arrows whose own stack is 20), "plain" (a longsword of material 70, cost 25) and "bare" (a longsword and nothing
/// else).
fn bench() -> Bench {
    let mut b = Bench::new();
    let template = |base, material, stack, tag: &str| ItemTemplate {
        base_item: base,
        material,
        stack,
        tag: tag.into(),
        ability: -1,
        ..Default::default()
    };
    b.data
        .items
        .insert("quiver".into(), template(ARROWS_BASE, 0, QUIVER_STACK, "quiver"));
    b.data.items.insert(
        "plain".into(),
        ItemTemplate {
            cost: PLAIN_COST,
            ..template(LONGSWORD, PLAIN_MATERIAL, 1, "plain")
        },
    );
    b.data.items.insert("bare".into(), template(LONGSWORD, 0, 1, "bare"));
    b.data.items.insert("gen_im_potion".into(), template(0, 0, 1, ""));
    b.data
        .ints
        .insert((MATERIAL_TYPES, "material".into(), PLAIN_MATERIAL), PLAIN_RULE);
    b.data.ints.insert(
        (materialrules::ID, "runecount".into(), PLAIN_RULE),
        PLAIN_RUNE_SLOTS as i32,
    );
    b.data.floats.insert(
        (materialrules::ID, "costmultiplier".into(), PLAIN_RULE),
        PLAIN_MULTIPLIER,
    );
    b
}

/// CreateItemOnObject(resref, on, count, tag), run by `on`: what it left on the stack.
fn create(b: &mut Bench, resref: &str, on: u32, count: i32, tag: &str) -> Vec<Value> {
    let args = [
        Value::Resource(Arc::from(resref)),
        O(on),
        I(count),
        S(Arc::from(tag)),
        I(0),
        I(1),
    ];
    b.call(on, CREATE_ITEM_ON_OBJECT, &args)
}

/// An object placed in the bench's area: a placeable named `tag`, no items in it.
fn placeable(b: &mut Bench, tag: &str) -> u32 {
    let area = b.area;
    b.w.add(ObjectType::Placeable, tag, "chest", area, Vec3::ZERO)
}

/// What GetItemValue answers for an item.
fn value(b: &mut Bench, caller: u32, item: u32) -> Vec<Value> {
    b.call(caller, GET_ITEM_VALUE, &[O(item)])
}

/// The stack each of `items` carries, in order.
fn stacks(b: &Bench, items: &[u32]) -> Vec<i32> {
    items.iter().map(|&i| b.w.item(i).unwrap().stack).collect()
}

/// The tables and the lists of items a test's placeable templates hold: the equip bench's tables over lists of its own
/// (the bench's own placeable lists are the chest's alone).
struct Stock {
    tables: Tables,
    lists: HashMap<String, Vec<TemplateItem>>,
}

impl Data for Stock {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.tables.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.tables.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.tables.m2da_string(table, column, row, file)
    }
    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        self.tables.m2da_rows(table, file)
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        self.tables.item_template(resref)
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.tables.placeable_state(appearance, state)
    }
    fn placeable_items(&self, resref: &str) -> Vec<TemplateItem> {
        self.lists.get(resref).cloned().unwrap_or_default()
    }
}

/// The tables with "quiver" (arrows whose own `.uti` stack is 5) and the list "box" of `entries`.
fn stock_of(entries: &[TemplateItem]) -> Stock {
    let mut tables = Tables::new();
    let quiver = ItemTemplate {
        stack: 5,
        ..tables.items["arrows"].clone()
    };
    tables.items.insert("quiver".into(), quiver);
    let lists = HashMap::from([("box".to_string(), entries.to_vec())]);
    Stock { tables, lists }
}

/// A backpack-list entry naming only its `.uti`: no field of its own.
fn listed(resref: &str) -> TemplateItem {
    TemplateItem {
        resref: resref.into(),
        slot: CHOOSE,
        set: ACTIVE,
        ..TemplateItem::default()
    }
}

/// The items a placeable holds after its template's list of `entries` is loaded, in its inventory's order.
fn loaded_from_list(entries: &[TemplateItem]) -> Vec<ItemData> {
    let mut w = World::default();
    let chest = w.add(ObjectType::Placeable, "box", "box", OBJECT_INVALID, Vec3::ZERO);
    let module = w.module();
    let mut b = Bench::over(w, module, stock_of(entries));
    b.with(|f| crate::game::items::give_placeable_items(&mut f.game, chest, "box"));
    let w = &b.w;
    w.holdings(chest)
        .unwrap()
        .inventory
        .iter()
        .map(|i| w.item(*i).cloned().unwrap())
        .collect()
}
