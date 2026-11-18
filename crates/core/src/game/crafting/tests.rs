//! Crafting's rule asked through its interface: a recipe made from the party's backpack, and the event the screen's
//! Create raises.

use super::*;
use crate::game::items::ItemData;
use crate::game::items::ItemTemplate;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::world;
use crate::world::state::object::ObjectType;

/// Recipe 1 (herbalism 1): 1 elfroot and 2 flasks make a poultice; recipe 2 has no product. Elfroot and flasks stack
/// (base 30, StackSize 99); a trap trigger (base 31) does not.
pub(super) struct Tables;

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 6 {
            return column
                .eq_ignore_ascii_case("StackSize")
                .then_some(if row == 30 { 99 } else { 1 });
        }
        if table != TABLE_RECIPES || !(1..=2).contains(&row) {
            return None;
        }
        Some(match column {
            "Skill" => 100061,
            "Type" => 3,
            "Count1" => 1,
            "Count2" => 2,
            "Count3" => i32::from(row == 1),
            _ => 0,
        })
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        if table != TABLE_RECIPES || !(1..=2).contains(&row) {
            return None;
        }
        Some(
            match (column, row) {
                ("Label", _) => "Poultice",
                ("Ingredient1", _) => "elfroot",
                ("Ingredient2", _) => "flask",
                ("Ingredient3", _) => "trigger",
                ("ItemCreated", 1) => "poultice.uti",
                _ => "",
            }
            .into(),
        )
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        let base = match resref {
            "elfroot" | "flask" | "poultice" => 30,
            "trigger" => 31,
            "recipe" => BASE_ITEM_RECIPE,
            _ => return None,
        };
        Some(ItemTemplate {
            base_item: base,
            stack: 1,
            tag: resref.into(),
            ability: -1,
            crafting_recipe: 1,
            ..Default::default()
        })
    }
}

pub(super) fn give(f: &mut Functions<'_>, resref: &str, stack: i32) -> u32 {
    let item = f.make_item(resref).unwrap();
    f.item_mut(item).unwrap().stack = stack;
    let party = f.world.party();
    f.put_in(party, item);
    item
}

#[test]
fn a_recipe_takes_its_ingredients_and_gives_its_product() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    *world.party_recipes_mut() = vec![1, 2];
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    give(&mut f, "elfroot", 3);
    give(&mut f, "flask", 1);
    give(&mut f, "flask", 1);
    give(&mut f, "trigger", 1);
    // 0x007615F0 compares the tag exactly: another case counts none.
    assert_eq!(f.backpack_count("FLASK"), 0);
    assert_eq!(f.backpack_count("flask"), 2);
    assert!(craft_item(&mut f, 1, hero));
    assert!(!craft_item(&mut f, 1, hero), "the flasks and the trigger are used up");
    assert!(!craft_item(&mut f, 7, hero), "not known");
    assert_eq!(f.backpack_count("elfroot"), 2);
    assert_eq!(f.backpack_count("flask"), 0);
    assert_eq!(f.backpack_count("trigger"), 0);
    assert_eq!(f.backpack_count("poultice"), 1);
}

/// A world with a hero, the given known recipes, and in the backpack all recipe 1 needs (1 elfroot, 2 flasks, a trigger).
pub(super) fn stocked(recipes: Vec<i32>) -> (World, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    *world.party_recipes_mut() = recipes;
    (world, hero)
}

pub(super) fn stock(f: &mut Functions<'_>) {
    give(f, "elfroot", 1);
    give(f, "flask", 2);
    give(f, "trigger", 1);
}

/// 0x0073FD60 searches the whole list: a recipe known after others (here last) is found, and the craft goes on.
#[test]
fn a_recipe_known_anywhere_in_the_list_is_crafted() {
    let (mut world, hero) = stocked(vec![5, 9, 1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("poultice"), 1);
    assert_eq!(f.backpack_count("elfroot"), 0);
}

/// 0x0073FD60 finds no equal element: a recipe in the table but not known makes nothing and takes nothing (0x0073FE00).
#[test]
fn a_recipe_not_in_the_known_list_makes_nothing() {
    let (mut world, hero) = stocked(vec![2, 5]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert!(!craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("poultice"), 0);
    assert_eq!(f.backpack_count("elfroot"), 1);
    assert_eq!(f.backpack_count("flask"), 2);
    assert_eq!(f.backpack_count("trigger"), 1);
}

/// `Tables` with recipe 1's Count3 (its trigger) 0.
struct NoTrigger;

impl Data for NoTrigger {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        if table == TABLE_RECIPES && column == "Count3" {
            return Some(0);
        }
        Tables.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        Tables.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        Tables.m2da_string(table, column, row, file)
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        Tables.item_template(resref)
    }
}

/// 0x0073FF81-0x0073FFA9: one ingredient short (no trigger) and nothing is made, nothing taken, even of those that were
/// there.
#[test]
fn a_craft_with_an_ingredient_short_takes_nothing() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    give(&mut f, "elfroot", 1);
    give(&mut f, "flask", 2);
    assert!(!craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("elfroot"), 1);
    assert_eq!(f.backpack_count("flask"), 2);
    assert_eq!(f.backpack_count("poultice"), 0);
}

/// JLE at 0x0073FF86 and 0x0074008D: an ingredient of count 0 is neither asked for nor taken.
#[test]
fn a_craft_neither_checks_nor_takes_a_count_of_zero() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&NoTrigger);
    give(&mut f, "elfroot", 1);
    give(&mut f, "flask", 2);
    assert!(craft_item(&mut f, 1, hero), "no trigger needed");
    give(&mut f, "elfroot", 1);
    give(&mut f, "flask", 2);
    give(&mut f, "trigger", 1);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("trigger"), 1, "the trigger is not taken");
}

/// 0x0074002F: a product whose template does not load (recipe 2, no ItemCreated) makes nothing and takes nothing.
#[test]
fn a_craft_with_no_product_template_takes_nothing() {
    let (mut world, hero) = stocked(vec![2]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert!(!craft_item(&mut f, 2, hero));
    assert_eq!(f.backpack_count("elfroot"), 1);
    assert_eq!(f.backpack_count("flask"), 2);
}

/// 0x007400BF-0x007400D9: a stack bigger than the count loses only the count and keeps the rest.
#[test]
fn a_craft_takes_only_the_count_from_a_bigger_stack() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    give(&mut f, "elfroot", 5);
    give(&mut f, "flask", 3);
    give(&mut f, "trigger", 1);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("elfroot"), 4);
    assert_eq!(f.backpack_count("flask"), 1);
}

/// 0x007400EA-0x007400F7: an item that does not stack goes whole and counts 1: of two triggers one is left.
#[test]
fn a_craft_takes_a_non_stacking_item_whole_as_one() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    give(&mut f, "trigger", 1);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("trigger"), 1);
}

/// 0x00740093-0x00740128: the first item of the tag is taken, then the next, until the count is met: a stack of 1
/// then one of 5 for 2 flasks leaves the 5 at 4.
#[test]
fn a_craft_takes_from_the_first_items_until_the_count_is_met() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    give(&mut f, "elfroot", 1);
    let first = give(&mut f, "flask", 1);
    let second = give(&mut f, "flask", 5);
    give(&mut f, "trigger", 1);
    assert!(craft_item(&mut f, 1, hero));
    let party = f.world.party();
    assert!(
        !f.world.get(party).unwrap().inventory.contains(&first),
        "the first stack is taken whole"
    );
    assert_eq!(f.item(second).map(|d| d.stack), Some(4));
}

/// 0x0074014F, 0x0074018F: the product is added to the party's backpack and the craft answers that it made one.
#[test]
fn a_craft_adds_the_product_to_the_backpack() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert_eq!(f.backpack_count("poultice"), 0);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("poultice"), 1);
}

/// The module's script in the CraftItem tests.
pub(super) const MODULE_SCRIPT: &str = "module_core";

pub(super) struct ModuleScripts(std::sync::Arc<crate::scripting::machine::Script>);

impl crate::scripting::events::Scripts for ModuleScripts {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        (name == MODULE_SCRIPT).then(|| self.0.clone())
    }
}

/// The module's script: prints its event's type, creator, target and object 0, one line each.
pub(super) fn module_script() -> ModuleScripts {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, INT_TO_STRING,
        OBJECT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    let mut ops = vec![
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
    ];
    for getter in [GET_EVENT_CREATOR, GET_EVENT_TARGET] {
        ops.extend([
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(getter, 1),
            action(OBJECT_TO_STRING, 1),
            action(PRINT_STRING, 2),
        ]);
    }
    ops.extend([
        int(0),
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_OBJECT, 2),
        action(OBJECT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        Op::Retn,
    ]);
    ModuleScripts(std::sync::Arc::new(Script::assemble(MODULE_SCRIPT, ops)))
}

/// What the module's script printed: (type, creator, target, object 0) for each event it heard.
pub(super) fn heard(log: &[String]) -> Vec<[String; 4]> {
    log.chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| [c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone()])
        .collect()
}

/// The event 0x00726430 delivers: EVENT_TYPE_CRAFT_ITEM, from the module to the module, object 0 the character.
pub(super) fn craft_event(module: u32, character: u32) -> [String; 4] {
    let id = |o: u32| (o as i32).to_string();
    [EVENT_CRAFT_ITEM.to_string(), id(module), id(module), id(character)]
}

/// 0x0072646A: with no party `Inventory` (party +0x20C null) nothing is crafted, no event is raised, and the answer is false.
#[test]
fn the_create_message_without_the_party_does_nothing() {
    let (mut world, hero) = stocked(vec![1]);
    let module = world.module();
    world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let party = world.party();
    world.destroy(party);
    let mut scripts = module_script();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    f.scripts = Some(&mut scripts);
    assert!(!craft_item(&mut f, 1, hero));
    assert!(heard(&f.log).is_empty(), "{:?}", f.log);
    assert_eq!(f.backpack_count("poultice"), 0);
}

/// 0x00726478: the recipe (message +4) is crafted on the party's `Inventory` (0x0073FE00): the ingredients are taken
/// from the backpack and the product put in it.
#[test]
fn the_create_message_crafts_the_recipe() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("poultice"), 1);
    assert_eq!(f.backpack_count("elfroot"), 0);
    assert_eq!(f.backpack_count("flask"), 0);
    assert_eq!(f.backpack_count("trigger"), 0);
}

/// 0x0072649C, 0x007264E2, 0x007264F3: EVENT_TYPE_CRAFT_ITEM (0x66) is delivered at once to the module, the module its
/// creator and target, and object 0 is the message's character (+8, `SetObject(0, …)` at 0x007264B3).
#[test]
fn the_create_message_delivers_craft_item_to_the_module() {
    assert_eq!(EVENT_CRAFT_ITEM, 0x66);
    let (mut world, hero) = stocked(vec![1]);
    let module = world.module();
    world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let mut scripts = module_script();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    f.scripts = Some(&mut scripts);
    assert!(craft_item(&mut f, 1, hero));
    assert_eq!(heard(&f.log), vec![craft_event(module, hero)], "{:?}", f.log);
}

/// 0x007264A3: object 0 is the character the message names, whoever it is (not the hero).
#[test]
fn the_create_message_gives_the_messages_character_as_object_0() {
    let (mut world, hero) = stocked(vec![1]);
    let area = world.get(hero).unwrap().area;
    let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    let module = world.module();
    world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let mut scripts = module_script();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    f.scripts = Some(&mut scripts);
    craft_item(&mut f, 1, other);
    assert_eq!(heard(&f.log), vec![craft_event(module, other)], "{:?}", f.log);
}

/// 0x00726478 to 0x0072647D: CraftRecipe's answer is never read, so the event is raised where nothing is made (a recipe
/// not known, an ingredient short).
#[test]
fn the_create_message_raises_the_event_when_nothing_is_made() {
    let (mut world, hero) = stocked(vec![1]);
    let module = world.module();
    world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let mut scripts = module_script();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    f.scripts = Some(&mut scripts);
    assert!(!craft_item(&mut f, 1, hero), "no ingredients");
    assert!(!craft_item(&mut f, 7, hero), "not known");
    assert_eq!(
        heard(&f.log),
        vec![craft_event(module, hero), craft_event(module, hero)],
        "{:?}",
        f.log
    );
    assert_eq!(f.backpack_count("poultice"), 0);
}

/// 0x00726518: the ingredients are counted again after the craft (CountIngredientsMessage 0x007262D0), so each Have read
/// once the handler returns is the backpack's after the craft.
#[test]
fn the_create_message_counts_after_the_craft() {
    let (mut world, hero) = stocked(vec![1]);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    give(&mut f, "flask", 3);
    let row = recipe_row(&Tables, 1).unwrap();
    craft_item(&mut f, 1, hero);
    let have: Vec<i32> = row.ingredients.iter().map(|(tag, _)| f.backpack_count(tag)).collect();
    assert_eq!(have, vec![0, 3, 0]);
}

/// 0x0073FD60 over an empty list (begin == end) is false: with no known recipe nothing is made.
#[test]
fn with_no_known_recipe_nothing_is_made() {
    let (mut world, hero) = stocked(Vec::new());
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    stock(&mut f);
    assert!(!craft_item(&mut f, 1, hero));
    assert_eq!(f.backpack_count("poultice"), 0);
    assert_eq!(f.backpack_count("flask"), 2);
}

/// The craft counts the `Inventory`'s +8, the `Backpack` (LEA ECX, [EDI + 0x8] at 0x0073FF6C): a plot item, kept in the plot
/// items' list, is no ingredient; and the tag is compared exactly (a tag that differs only in case does not count).
#[test]
fn crafting_counts_the_backpack_alone_and_compares_tags_exactly() {
    let (mut w, _) = world();
    let party = w.party();
    for (tag, plot) in [("elfroot", true), ("elfroot", false), ("Elfroot", false)] {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.plot = plot;
        data.owner = party;
        w.get_mut(i).unwrap().item = Some(data);
        w.get_mut(party).unwrap().inventory.push(i);
    }
    assert_eq!(
        crate::scripting::commands::Functions::new(&mut w).backpack_count("elfroot"),
        1
    );
}
