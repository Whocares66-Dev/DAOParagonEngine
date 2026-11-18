//! Crafting's contract (the trade page, part 5, properties 8 and 9): what a player and a script observe of a craft and of
//! a recipe learnt, asked through the screen's Create and the inventory's add, naming the exe's addresses. Both exact.

use super::tests::{MODULE_SCRIPT, Tables, craft_event, give, heard, module_script, stocked};
use super::*;

/// Property 8 (`Inventory::CraftRecipe` 0x0073FE00, `GUICrafting::HandleMessage_CraftItemMessage` 0x00726430): with recipe 1
/// learnt and its ingredients in the party's backpack (1 elfroot, 2 flasks, a trigger), the backpack is short exactly those,
/// taken from the first items of each tag in list order (the first stack of elfroot, of 1, before the one of 5), and holds one more
/// poultice; plot items are not counted (0x0073FF6C); short of an ingredient nothing changes; and either way the module's
/// script ran EVENT_TYPE_CRAFT_ITEM with object 0 the character before the call returned.
#[test]
fn a_craft_takes_exactly_its_ingredients_and_raises_its_event() {
    let (mut world, hero) = stocked(vec![1]);
    let module = world.module();
    world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
    let mut scripts = module_script();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    f.scripts = Some(&mut scripts);
    let first = give(&mut f, "elfroot", 1);
    let second = give(&mut f, "elfroot", 5);
    give(&mut f, "flask", 2);
    give(&mut f, "trigger", 1);
    let plot = give(&mut f, "trigger", 1);
    f.item_mut(plot).unwrap().plot = true;
    assert_eq!(f.backpack_count("trigger"), 1, "a plot item is no ingredient");
    assert!(craft_item(&mut f, 1, hero));
    assert!(f.world.get(first).is_none(), "the first stack of the tag goes first");
    assert_eq!(f.item(second).unwrap().stack, 5, "the recipe asks for one elfroot");
    assert_eq!(
        ["elfroot", "flask", "trigger", "poultice"].map(|t| f.backpack_count(t)),
        [5, 0, 0, 1]
    );
    assert!(f.world.get(plot).is_some());
    // Short of flasks now: nothing changes, and the event is raised all the same.
    assert!(!craft_item(&mut f, 1, hero));
    assert_eq!(["elfroot", "poultice"].map(|t| f.backpack_count(t)), [5, 1]);
    assert_eq!(heard(&f.log), [craft_event(module, hero), craft_event(module, hero)]);
}

/// Property 9 (`Inventory::Add` 0x00740A58, `Inventory::LearnRecipe` 0x007408B0): a recipe item that is not a plot item,
/// arriving in the party's inventory, leaves no item; the list holds its recipe once however many arrive; no event is
/// queued.
#[test]
fn a_recipe_item_is_learnt_once_and_leaves_no_item() {
    let (mut world, _) = stocked(Vec::new());
    let party = world.party();
    let mut f = Functions::new(&mut world);
    f.data = Some(&Tables);
    let queued = f.world.pending_events().len();
    let held = f.world.backpack(party).len();
    f.create_items("recipe", party, 1, "", true);
    f.create_items("recipe", party, 1, "", true);
    assert_eq!(f.world.party_recipes(), [1]);
    assert_eq!(f.world.backpack(party).len(), held);
    assert_eq!(f.world.pending_events().len(), queued);
}
