//! Crafting's requirements (`Inventory::CraftRecipe` 0x0073FE00 and the screen's Create,
//! `GUICrafting::HandleMessage_CraftItemMessage` 0x00726430; a recipe learnt, `Inventory::LearnRecipe` 0x007408B0),
//! each the description of the one test that checks it, in the form of the store's (crates/core/src/game/store/
//! contract_tests.rs). A test crafts as the screen's Create does ([`craft_item`]) and reads what the player's backpack
//! holds and what the module's script hears.

use super::*;
use crate::game::items::contract_tests::Bench;
use crate::game::items::{ItemData, ItemTemplate};
use crate::math::Vec3;
use crate::scripting::event_types::craft_item::KIND as EVENT_CRAFT_ITEM;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

/// The rows' named answers.
const BY_HERO: bool = true;
const BY_OTHER: bool = false;
const EMPTY_PACK: bool = false;
const MADE: bool = true;
const NOT_MADE: bool = false;
const STOCKED: bool = true;

/// Recipe 1 (herbalism 1): 1 elfroot, 2 flasks and a trap trigger make a poultice; recipe 2 has no product. Elfroot,
/// flasks and poultices stack (base 30, StackSize 99); a trap trigger (base 31) does not.
/// Rows 3..=5 exercise a missing Skill cell, repeated tags, and nonpositive counts.
struct Tables;

/// The stackable base item of the fixture, and the base item that does not stack.
const STACKING: i32 = 30;
const SINGLE: i32 = 31;
/// The fixture's StackSize of the stacking base item.
const STACK_SIZE: i32 = 99;

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table == 6 {
            return column
                .eq_ignore_ascii_case("StackSize")
                .then_some(if row == STACKING { STACK_SIZE } else { 1 });
        }
        if table != TABLE_RECIPES || !(1..=5).contains(&row) {
            return None;
        }
        if row == 3 && column == "Skill" {
            return None;
        }
        Some(match column {
            "Skill" => 100061,
            "Type" => 3,
            "Count1" => {
                if row == 5 {
                    -1
                } else {
                    1
                }
            }
            "Count2" => {
                if row == 5 {
                    0
                } else {
                    2
                }
            }
            "Count3" => i32::from(row == 1),
            _ => 0,
        })
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        if table != TABLE_RECIPES || !(1..=5).contains(&row) {
            return None;
        }
        Some(
            match (column, row) {
                ("Label", _) => "Poultice",
                ("Ingredient1", _) => "elfroot",
                ("Ingredient2", 4) => "elfroot",
                ("Ingredient2", _) => "flask",
                ("Ingredient3", _) => "trigger",
                ("ItemCreated", 1 | 3..=5) => "poultice.uti",
                _ => "",
            }
            .into(),
        )
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        let base = match resref {
            "elfroot" | "flask" | "poultice" => STACKING,
            "trigger" => SINGLE,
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

/// An item of `resref` with the stack given put in the party's backpack.
fn give<T: Data>(b: &mut Bench<T>, resref: &str, stack: i32) -> u32 {
    b.with(|f| {
        let item = crate::game::items::inventory::make_item(&mut f.game, resref).unwrap();
        f.game.world.item_mut(item).unwrap().stack = stack;
        let party = f.game.world.party();
        crate::game::items::inventory::put_in(&mut f.game, party, item);
        item
    })
}

/// A hero in an area and the party's learnt recipes given, on a bench of `tables`.
fn learnt<T: Data>(recipes: Vec<i32>, tables: T) -> (Bench<T>, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    *world.party_recipes_mut() = recipes;
    (Bench::over(world, area, tables), hero)
}

/// What recipe 1 needs put in the backpack: 1 elfroot, 2 flasks, a trigger.
fn stock<T: Data>(b: &mut Bench<T>) {
    give(b, "elfroot", 1);
    give(b, "flask", 2);
    give(b, "trigger", 1);
}

/// The counts of the fixture's four tags in the backpack: elfroot, flask, trigger, poultice.
fn counts<T: Data>(b: &mut Bench<T>) -> [i32; 4] {
    b.with(|f| {
        ["elfroot", "flask", "trigger", "poultice"]
            .map(|t| crate::game::crafting::backpack_count(f.game.world, f.game.tables, t))
    })
}

/// The screen's Create for `recipe` and `character`: whether anything was made.
fn craft<T: Data>(b: &mut Bench<T>, recipe: i32, character: u32) -> bool {
    b.with(|f| crate::game::crafting::craft_item(&mut f.game, recipe, character))
}

/// The module's script in the Create tests.
const MODULE_SCRIPT: &str = "module_core";

/// The module's script: prints its event's type, creator, target and object 0, one line each.
fn module_script_ops() -> Vec<crate::scripting::machine::Op> {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, INT_TO_STRING,
        OBJECT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::machine::Op;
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
    ]);
    ops
}

/// What the module's script printed: (type, creator, target, object 0) for each event it heard.
fn heard(log: &[String]) -> Vec<[String; 4]> {
    log.chunks(4)
        .filter(|c| c.len() == 4)
        .map(|c| [c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone()])
        .collect()
}

/// CRAFT_ITEM as the module's script hears it: from the module, no target (the module's handler sets none), object 0
/// the character.
fn craft_event(module: u32, character: u32) -> [String; 4] {
    let id = |o: u32| (o as i32).to_string();
    [
        EVENT_CRAFT_ITEM.to_string(),
        id(module),
        id(OBJECT_INVALID),
        id(character),
    ]
}

/// A take's case: whether recipe 1 asks for no trigger, the backpack (resref, stack) beside one elfroot, and the counts
/// of elfroot, flask, trigger and poultice after.
struct Take {
    case: &'static str,
    no_trigger: bool,
    pack: &'static [(&'static str, i32)],
    after: [i32; 4],
}

/// Whether recipe 1 asks for its trigger (`Tables`) or not (`NoTrigger`), as a row says it.
const WITH_TRIGGER: bool = false;
const NO_TRIGGER: bool = true;

const fn take(case: &'static str, no_trigger: bool, pack: &'static [(&'static str, i32)], after: [i32; 4]) -> Take {
    Take {
        case,
        no_trigger,
        pack,
        after,
    }
}

/// When the Create message names a learnt recipe whose ingredients the backpack holds, the inventory shall immediately
/// take each count from the first items of its tag in list order.
/// [CraftRecipe 0x0073FE00: 0x00740093..0x00740128, 0x007400BF..0x007400F7, the JLE at 0x0074008D]
#[test]
fn a_craft_takes_each_ingredients_count_from_the_first_items_of_its_tag() {
    const EXACT: &[(&str, i32)] = &[("flask", 2), ("trigger", 1)];
    const BIGGER: &[(&str, i32)] = &[("flask", 3), ("trigger", 1)];
    const ONE_THEN_FIVE: &[(&str, i32)] = &[("flask", 1), ("flask", 5), ("trigger", 1)];
    const TWO_TRIGGERS: &[(&str, i32)] = &[("flask", 2), ("trigger", 1), ("trigger", 1)];
    const CASES: [Take; 5] = [
        take("exactly what is needed", WITH_TRIGGER, EXACT, [0, 0, 0, 1]),
        take("a bigger stack keeps the rest", WITH_TRIGGER, BIGGER, [0, 1, 0, 1]),
        take("1 then 5 for 2", WITH_TRIGGER, ONE_THEN_FIVE, [0, 4, 0, 1]),
        take("a single item goes as one", WITH_TRIGGER, TWO_TRIGGERS, [0, 0, 1, 1]),
        take("a count of 0 is not taken", NO_TRIGGER, EXACT, [0, 0, 1, 1]),
    ];
    for Take {
        case,
        no_trigger,
        pack,
        after,
    } in CASES
    {
        let (mut b, hero) = learnt(vec![1], Tables);
        give(&mut b, "elfroot", 1);
        let made: Vec<u32> = pack.iter().map(|(r, n)| give(&mut b, r, *n)).collect();
        let tables: &dyn Data = if no_trigger { &NoTrigger } else { &Tables };
        assert!(
            b.with_tables(Some(tables), |f| crate::game::crafting::craft_item(
                &mut f.game,
                1,
                hero
            )),
            "{case}"
        );
        assert_eq!(counts(&mut b), after, "{case}");
        if pack == ONE_THEN_FIVE {
            assert!(b.gone(made[0]), "{case}: the first stack is taken whole");
            assert_eq!(b.w.item(made[1]).map(|d| d.stack), Some(4), "{case}");
        }
    }
    let (mut b, hero) = learnt(vec![1], NoTrigger);
    give(&mut b, "elfroot", 1);
    give(&mut b, "flask", 2);
    assert!(craft(&mut b, 1, hero), "a count of 0 is not asked for");
}

/// When a craft takes its ingredients, the inventory shall immediately add one item of the recipe's product to the
/// backpack and answer that it made one. [CraftRecipe 0x0074014F, 0x0074018F; the recipe found anywhere in the learnt
/// list, 0x0073FD60]
#[test]
fn a_craft_adds_its_product_to_the_backpack() {
    for (case, known) in [
        ("the only recipe learnt", vec![1]),
        ("learnt after others", vec![5, 9, 1]),
    ] {
        let (mut b, hero) = learnt(known, Tables);
        stock(&mut b);
        assert_eq!(counts(&mut b)[3], 0, "{case}");
        assert!(craft(&mut b, 1, hero), "{case}");
        assert_eq!(counts(&mut b), [0, 0, 0, 1], "{case}");
    }
}

/// If the recipe is not learnt, an ingredient is short or its product's template does not load, then the inventory
/// shall immediately change nothing. [CraftRecipe 0x0073FE00: 0x0073FD60, 0x0073FF81..0x0073FFA9, 0x0074002F]
#[test]
fn a_craft_that_cannot_be_made_changes_nothing() {
    let full: &[(&str, i32)] = &[("elfroot", 1), ("flask", 2), ("trigger", 1)];
    let no_trigger: &[(&str, i32)] = &[("elfroot", 1), ("flask", 2)];
    let one_flask: &[(&str, i32)] = &[("elfroot", 1), ("flask", 1), ("trigger", 1)];
    let cases = [
        ("not learnt", vec![2, 5], 1, full),
        ("no recipe learnt", vec![], 1, full),
        ("not in the table", vec![1], 7, full),
        ("a trigger short", vec![1], 1, no_trigger),
        ("a flask short", vec![1], 1, one_flask),
        ("no product template", vec![2], 2, full),
    ];
    for (case, known, recipe, pack) in cases {
        let (mut b, hero) = learnt(known, Tables);
        for (r, n) in pack {
            give(&mut b, r, *n);
        }
        let before = counts(&mut b);
        assert!(!craft(&mut b, recipe, hero), "{case}");
        assert_eq!(counts(&mut b), before, "{case}");
    }
}

/// When a craft counts an ingredient, the inventory shall count the backpack's items of its exact tag alone, no plot
/// item. [CraftRecipe: LEA ECX, [EDI + 0x8] at 0x0073FF6C; the tag compared at 0x007615F0]
#[test]
fn a_craft_counts_the_backpacks_items_of_the_exact_tag() {
    let (w, area) = crate::test_support::world();
    let mut b = Bench::over(w, area, Tables);
    let party = b.w.party();
    // (tag, stack, plot)
    let cases = [
        ("elfroot", 1, true),
        ("elfroot", 1, false),
        ("Elfroot", 1, false),
        ("elfroot", 1, false),
    ];
    for (tag, stack, plot) in cases {
        let i = b.w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack,
            ..Default::default()
        });
        data.plot = plot;
        data.owner = party;
        b.w.insert_part(i, data);
        b.w.holdings_mut(party).unwrap().inventory.push(i);
    }
    let counted = b.with_tables(None, |f| {
        (
            crate::game::crafting::backpack_count(f.game.world, f.game.tables, "elfroot"),
            crate::game::crafting::backpack_count(f.game.world, f.game.tables, "ELFROOT"),
        )
    });
    assert_eq!(counted, (2, 0));
}

/// When the Create message is handled, the crafting screen shall immediately deliver CRAFT_ITEM (102) to the module,
/// from the module with no target, object 0 the message's character, whether anything was made or not.
/// [HandleMessage_CraftItemMessage 0x00726478..0x007264F3: +0x24 at 0x007264E2, no +0x28; AIMaster::DeliverNow
/// 0x0064AD80]
#[test]
fn the_create_message_delivers_craft_item_to_the_module() {
    assert_eq!(EVENT_CRAFT_ITEM, 0x66);
    let cases = [
        ("made", STOCKED, 1, MADE, BY_HERO),
        ("made for another character", STOCKED, 1, MADE, BY_OTHER),
        ("the ingredients missing", EMPTY_PACK, 1, NOT_MADE, BY_HERO),
        ("not learnt", STOCKED, 7, NOT_MADE, BY_HERO),
    ];
    for (case, stocked, recipe, made, by_hero) in cases {
        let (mut b, hero) = learnt(vec![1], Tables);
        let area = b.area;
        let other = b.w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        let module = b.w.module();
        if stocked {
            stock(&mut b);
        }
        b.w.script_state_mut(module).unwrap().script = MODULE_SCRIPT.into();
        b.scripts.add(MODULE_SCRIPT, module_script_ops());
        let character = if by_hero { hero } else { other };
        assert_eq!(craft(&mut b, recipe, character), made, "{case}");
        assert_eq!(heard(&b.printed()), [craft_event(module, character)], "{case}");
        let left: Vec<i32> = recipe_row(&Tables, 1)
            .unwrap()
            .ingredients
            .iter()
            .map(|(tag, _)| b.with(|f| crate::game::crafting::backpack_count(f.game.world, f.game.tables, tag)))
            .collect();
        let want = if made || !stocked { vec![0, 0, 0] } else { vec![1, 2, 1] };
        assert_eq!(
            left, want,
            "{case}: the counts after the handler are the backpack's after the craft"
        );
    }
}

/// If the party has no inventory, then the crafting screen shall immediately craft nothing and deliver no event.
/// [HandleMessage_CraftItemMessage 0x0072646A]
#[test]
fn the_create_message_without_the_party_does_nothing() {
    let (mut b, hero) = learnt(vec![1], Tables);
    let module = b.w.module();
    b.w.script_state_mut(module).unwrap().script = MODULE_SCRIPT.into();
    b.scripts.add(MODULE_SCRIPT, module_script_ops());
    let party = b.w.party();
    b.w.destroy(party);
    assert!(!craft(&mut b, 1, hero));
    let printed = b.printed();
    assert!(heard(&printed).is_empty(), "{printed:?}");
}

/// When a recipe item that is no plot item arrives in the party's inventory, the inventory shall immediately hold its
/// recipe in its list once and keep no item, raising no event. [Inventory::Add 0x00740A58, Inventory::LearnRecipe
/// 0x007408B0]
#[test]
fn a_recipe_item_is_learnt_once_and_leaves_no_item() {
    let (mut b, _) = learnt(Vec::new(), Tables);
    let party = b.w.party();
    let queued = b.w.pending_events().len();
    let held = b.w.backpack(party).len();
    b.with(|f| crate::game::items::inventory::create_items(&mut f.game, "recipe", party, 1, "", true));
    b.with(|f| crate::game::items::inventory::create_items(&mut f.game, "recipe", party, 1, "", true));
    assert_eq!(b.w.party_recipes(), [1]);
    assert_eq!(b.w.backpack(party).len(), held);
    assert_eq!(b.w.pending_events().len(), queued);
}

/// CraftRecipe reads ingredient counts/tags and ItemCreated only; Skill is a screen requirement,
/// not a requirement on the message. [0x0073FE97..0x0073FFCE; craft call 0x00726478]
#[test]
fn a_message_crafts_a_recipe_without_a_skill_cell() {
    let (mut b, hero) = learnt(vec![3], Tables);
    give(&mut b, "elfroot", 1);
    give(&mut b, "flask", 2);
    assert!(recipe_row(&Tables, 3).is_none());
    assert!(craft(&mut b, 3, hero));
    assert_eq!(counts(&mut b), [0, 0, 0, 1]);
}

/// Counts are checked independently before any ingredient is removed, then consumed in column
/// order; duplicate tags are not combined. [0x0073FF81..0x0073FFA9, 0x00740087..0x00740141]
#[test]
fn duplicate_ingredient_tags_are_checked_separately() {
    let (mut b, hero) = learnt(vec![4], Tables);
    give(&mut b, "elfroot", 2);
    assert!(craft(&mut b, 4, hero));
    assert_eq!(counts(&mut b), [0, 0, 0, 1]);
}

/// Nonpositive counts skip both the availability check and removal.
/// [0x0073FF81..0x0073FF86, 0x0074008B..0x0074008D]
#[test]
fn nonpositive_ingredients_do_not_require_items() {
    let (mut b, hero) = learnt(vec![5], Tables);
    assert!(craft(&mut b, 5, hero));
    assert_eq!(counts(&mut b), [0, 0, 0, 1]);
}

/// The location removes and destroys an ingredient without the script RemoveItem handler's
/// made-ammunition exemption. [0x007400D9, 0x007400F7, 0x00740113]
#[test]
fn crafting_removes_made_items_from_the_backpack() {
    let (mut b, hero) = learnt(vec![1], Tables);
    stock(&mut b);
    let items = b.w.party_backpack();
    let trigger = *items.last().unwrap();
    b.w.item_mut(trigger).unwrap().made = true;
    assert!(craft(&mut b, 1, hero));
    assert_eq!(counts(&mut b), [0, 0, 0, 1]);
    // Each out of the pack, its destroy queued (slot 0x198 with 0 at 0x00740113).
    assert!(
        items
            .iter()
            .all(|&item| b.gone(item) && !b.w.party_backpack().contains(&item))
    );
}

/// CountByTag adds stack sizes with 32-bit ADD, not a checked host sum.
/// [0x00761676, nonstackable increment 0x0076167A]
#[test]
fn backpack_ingredient_counts_wrap_at_32_bits() {
    let (mut b, _) = learnt(vec![], Tables);
    give(&mut b, "elfroot", i32::MAX);
    give(&mut b, "elfroot", 1);
    assert_eq!(counts(&mut b)[0], i32::MIN);
}
