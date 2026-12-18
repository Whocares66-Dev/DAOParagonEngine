//! Crafting (herbalism, poison-making, trap-making): backpack items exchanged for a new item by a recipe the party has
//! learnt.
//!
//! Crafting has no object of its own. Its state is one list on each `Inventory`: the ids of the recipes learnt, in the
//! order learnt, none twice; the party's is the one the crafting screen uses ([`World::party_recipes`]). A recipe is a
//! row of crafting_recipes (table 144): up to four ingredients, each a tag and a count, and the template of what it
//! makes.
//!
//! What happens, in order:
//! - learning: an item of base item 108 (a recipe) that is not a plot item, arriving in any `Inventory`, is not placed:
//!   its recipe id is added to that inventory's list if absent and the item deleted, with no event and no notice (the
//!   inventory's add routes it: `Inventory::Add` 0x00740A58, `Inventory::LearnRecipe` 0x007408B0, [`learn_recipe`]; the
//!   items' add);
//! - crafting ([`craft_item`], the screen's Create): the recipe made
//!   ([`craft_recipe`](crate::game::crafting::craft_recipe), below), then the module's EVENT_TYPE_CRAFT_ITEM, whether
//!   anything was made or not.
//!
//! A craft, in order: the recipe must be learnt and in the table; every ingredient with a count above 0 must be held,
//! the backpack's items of its tag counted (a stack its size, anything else 1; plot items, worn items and other
//! inventories not counted), else nothing changes; the product is made from its template, else nothing changes; each
//! ingredient is taken from the first items of its tag in list order and destroyed; the product is added to the
//! backpack by the backpack's own add, merging onto a like stack and telling the party, with no room asked.
//!
//! Nothing here asks for a skill: the screen enables Create only when the selected character has the recipe's skill and
//! the ingredients are there (Crafting.as). What the screen lists is the interface's
//! ([`crate::gui::panels::crafting`]).
//!
//! The exe's: `GUI::GUICrafting::HandleMessage_CraftItemMessage` 0x00726430 ([`craft_item`]), `Inventory::CraftRecipe`
//! 0x0073FE00 ([`craft_recipe`](crate::game::crafting::craft_recipe)), `ItemLocation::CountByTag` 0x007615F0
//! ([`backpack_count`](crate::game::crafting::backpack_count)), `ItemLocation::FindByTag` 0x007613A0.

use crate::game::Game;
use crate::game::items::inventory::{InventoryList, count_of};
use crate::tables::crafting_recipes;
use crate::world::World;
use crate::world::game::Data;
use std::collections::HashMap;

#[cfg(test)]
mod contract_tests;

/// crafting_recipes (m2da_base's id, the movie's `_2DA.TABLE_CRAFTING_RECIPES`).
pub use crate::tables::crafting_recipes::ID as TABLE_RECIPES;
/// bitm_base's row of a crafting recipe item.
pub const BASE_ITEM_RECIPE: i32 = 108;

impl World {
    /// The recipes the party's `Inventory` has learnt (`CCParty+0x20C`, its list +0x38), in the order learnt: the list
    /// a craft asks and the crafting screen shows. None without a party.
    pub fn party_recipes(&self) -> &[i32] {
        self.holdings(self.party()).map_or(&[], |p| &p.recipes)
    }

    /// The party's list, for a test to set.
    #[cfg(test)]
    pub(crate) fn party_recipes_mut(&mut self) -> &mut Vec<i32> {
        let party = self.party();
        &mut self.holdings_mut(party).expect("a party").recipes
    }
}

/// `Inventory::LearnRecipe` (0x007408B0): `recipe` appended to the list of the `Inventory` `holder` keeps (a creature's
/// own, or the party object's) unless the list holds it (`IndexOf` == -1, then `push_back`). The list's change notice
/// (its slot +0x24) is the interface's, which reads the list again.
pub(crate) fn learn_recipe(world: &mut World, holder: u32, recipe: i32) {
    if let Some(list) = world.holdings_mut(holder).map(|o| &mut o.recipes)
        && !list.contains(&recipe)
    {
        list.push(recipe);
    }
}

/// A row of crafting_recipes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeRow {
    pub id: i32,
    pub label: String,
    pub strref: i32,
    /// Its group on the screen, a row of crafting_recipe_types.
    pub kind: i32,
    /// The ability its maker needs: a rank of a crafting skill.
    pub skill: i32,
    /// Its ingredients with a count above 0, in column order: (tag, count).
    pub ingredients: Vec<(String, i32)>,
    /// ItemCreated: the product's template (".uti" kept as the table has it).
    pub product: String,
}

/// Row `id` of crafting_recipes; none where the table has no such row.
pub fn recipe_row(tables: &dyn Data, id: i32) -> Option<RecipeRow> {
    let skill = crafting_recipes::skill(tables, id)?;
    let ingredients = ingredients(tables, id);
    Some(RecipeRow {
        id,
        label: crafting_recipes::label(tables, id),
        strref: crafting_recipes::str_ref(tables, id),
        kind: crafting_recipes::type_(tables, id),
        skill,
        ingredients,
        product: crafting_recipes::item_created(tables, id),
    })
}

/// Positive ingredient columns in table order, shared by the screen and the inventory's craft.
fn ingredients(tables: &dyn Data, id: i32) -> Vec<(String, i32)> {
    crafting_recipes::ingredients(tables, id)
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// The screen's Create (`GUICrafting.CraftItem <recipe> <character>`): the craft, then EVENT_TYPE_CRAFT_ITEM delivered
/// at once to the module, from the module, with the character as object 0 and no target field (`AIMaster::DeliverNow`
/// 0x0064AD80 at 0x0072649C; the module's handler sets none, so its script reads -1). Nothing without the party's
/// `Inventory`. Whether an item was made; the event is raised either way, the craft's answer not being read
/// (0x00726478).
pub fn craft_item(game: &mut Game<'_>, recipe: i32, character: u32) -> bool {
    if game.world.get(game.world.party()).is_none() {
        return false;
    }
    let made = craft_recipe(game, recipe);
    let module = game.world.module();
    let e = crate::scripting::event_types::craft_item::crafted(module, character);
    if let Err(error) = crate::scripting::delivery::run_on_object(game, module, e) {
        game.note(format!("CRAFT_ITEM {recipe}: {error}"));
    }
    made
}

/// The backpack in consumption order. Plot items and copper live in separate locations.
fn backpack_items(world: &World) -> impl Iterator<Item = (u32, &str)> {
    world
        .inventory_list(world.party(), InventoryList::Backpack)
        .filter_map(|id| Some((id, world.get(id)?.tag.as_str())))
}

/// `ItemLocation::CountByTag` (0x007615F0) compares the exact tag including case (0x00761657).
pub fn backpack_count(world: &World, tables: &dyn Data, tag: &str) -> i32 {
    backpack_items(world)
        .filter(|&(_, name)| name == tag)
        .map(|(id, _)| count_of(world, tables, id))
        .fold(0, i32::wrapping_add)
}

/// A single count for the crafting panel's whole recipe list, valid for this refresh only.
pub(crate) fn backpack_counts<'a>(world: &'a World, tables: &dyn Data) -> HashMap<&'a str, i32> {
    let mut counts = HashMap::new();
    for (id, tag) in backpack_items(world) {
        let total = counts.entry(tag).or_insert(0i32);
        *total = total.wrapping_add(count_of(world, tables, id));
    }
    counts
}

/// One recipe made from the party's backpack (`Inventory::CraftRecipe` 0x0073FE00). False where nothing was made: a
/// recipe not learnt (0x0073FE5D) or not in the table, an ingredient short (0x0073FF98), a product that cannot be made
/// (0x0074002F); nothing has changed then.
fn craft_recipe(game: &mut Game<'_>, id: i32) -> bool {
    if !game.world.party_recipes().contains(&id) {
        return false;
    }
    // CraftRecipe reads only the ingredient columns and ItemCreated (0x0073FE97..0x0073FFCE),
    // never Skill. A row the screen cannot display can still be crafted by a message.
    let ingredients = ingredients(game.tables, id);
    if ingredients
        .iter()
        .any(|(tag, need)| backpack_count(game.world, game.tables, tag) < *need)
    {
        return false;
    }
    let template = crafting_recipes::item_created(game.tables, id);
    let Some(product) = crate::game::items::inventory::make_item(game, &template) else {
        return false;
    };
    for (tag, need) in &ingredients {
        use_up(game, tag, *need);
    }
    // The backpack's own add (`ItemLocation::AddItemFindingPlace` 0x00761940 at 0x0074014F), not the inventory's: the
    // product is not routed as a recipe, money or a plot item would be.
    let party = game.world.party();
    crate::game::items::inventory::add_to_location(game, product, party);
    true
}

/// `count` of a tag taken from the backpack and destroyed, from the first item of the tag on (`FindByTag` 0x007613A0):
/// a stack gives what is still needed up to its size, anything else goes whole and counts 1 (0x00740093..0x00740128).
fn use_up(game: &mut Game<'_>, tag: &str, count: i32) {
    let mut left = count;
    while left > 0 {
        let Some((item, _)) = backpack_items(game.world).find(|&(_, name)| name == tag) else {
            break;
        };
        let n = if crate::game::items::stacking::stacks(game.world, game.tables, item) {
            let n = left.min(game.world.item(item).map_or(0, |d| d.stack));
            left = left.wrapping_sub(n);
            n
        } else {
            left -= 1;
            -1
        };
        // The location's Remove, not the script RemoveItem handler: even made ammunition is
        // removed here (0x007400D9, 0x007400F7) and the returned item asked its destroy (slot 0x198 with 0, 0x00740113).
        if let Some((Some(taken), _)) = crate::game::items::inventory::take_count(game, item, n) {
            crate::game::items::inventory::for_script_destroy_object(game, taken, 0);
        }
    }
}
