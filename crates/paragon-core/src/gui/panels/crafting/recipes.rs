use super::{IngredientView, ItemDisplay, RecipeView};
use crate::game::crafting::{RecipeRow, recipe_row};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::pool::{RESREF_LEN, pool_key};
use std::borrow::Cow;

impl IngredientView {
    /// `GUI::Ingredient::Ingredient` (0x00725E70): an ingredient of tag `tag` and Need `need`, its Have 0 until counted
    /// (0x007262D0), its Name and Icon empty unless `read_display` (`ItemTemplate::ReadDisplay` 0x007532E0) finds the
    /// template whose resref is the tag made a `CResRef` (0x00A2A2B0: lower case, at most 32 characters) and gives
    /// them.
    fn ingredient(tag: String, need: i32, display: impl FnOnce(&str) -> ItemDisplay) -> Self {
        let ItemDisplay { name, icon, .. } = display(&template_key(&tag));
        Self {
            tag,
            name,
            icon,
            need,
            have: 0,
        }
    }
}

fn template_key(name: &str) -> Cow<'_, str> {
    if name.len() <= RESREF_LEN && !name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(pool_key(name))
    }
}

/// The recipe's Name as the screen shows it (0x007276E0): for a StrRef not 0 its text (`LocString` 0x004D1C70,
/// `GetText` 0x004D1EB0 at 0x0072787B; empty where the talk table has none), else "?" (0xAEC7B4) and the Label
/// (0x004C35F0).
fn recipe_name(data: &dyn Data, strref: i32, mut label: String) -> String {
    if strref != 0 {
        return data.string(strref).unwrap_or_default();
    }
    label.insert(0, '?');
    label
}

/// The rows the screen lists: each known recipe's, in the order known, whose Type is not 0 (0x007276E0: `CMP
/// [ESP+0x1C], 0` at 0x007279C9 tests the Type read at 0x007278E3; a row the table lacks leaves it 0).
fn listed(data: &dyn Data, world: &World) -> Vec<RecipeRow> {
    world
        .party_recipes()
        .iter()
        .filter_map(|&id| recipe_row(data, id))
        .filter(|r| r.kind != 0)
        .collect()
}

/// A recipe's ProductResRef: ItemCreated less its last 4 characters (`ECString::Left(size - 4)` at 0x00727A09, the
/// ".uti"); shorter than that, whole, as the substring's clamp leaves it.
fn product_resref(mut item_created: String) -> String {
    if let Some((end, _)) = item_created.char_indices().nth_back(3) {
        item_created.truncate(end);
    }
    item_created
}

/// `GUI::GUICrafting::OnShow` (0x007276E0): the screen's recipes. None without the party's `Inventory` (+0x20C,
/// 0x00727738). Else, the known list not empty (0x00640330) and crafting_recipes there, one `Recipe` (ctor 0x00726BE0)
/// per `listed` row: ID, Type, Skill, Name (`recipe_name`), ProductResRef (`product_resref`) and the product's display
/// (`ReadDisplay` 0x007532E0 of the ProductResRef made a `CResRef`, `display`), then an Ingredient per count above 0
/// (`GUI::Recipe::AddIngredient` 0x007273C0 appends it to the recipe's ingredients, +0xB0;
/// `IngredientView::ingredient`: its Name and Icon `display`'s of its tag's template). Then the counts
/// (`CountIngredientsMessage` 0x007262D0): each ingredient's Have the backpack's count of its tag.
pub fn gui_crafting_on_show(
    f: &Functions<'_>,
    mut display: impl FnMut(&str) -> ItemDisplay,
) -> Option<Vec<RecipeView>> {
    f.game.world.get(f.game.world.party())?;
    let mut recipes: Vec<RecipeView> = match f.game.tables {
        Some(data) => listed(data, f.game.world)
            .into_iter()
            .map(|row| {
                let resref = product_resref(row.product);
                let ItemDisplay {
                    name: product_name,
                    icon: product_icon,
                    description: product_description,
                    ability: product_ability,
                } = display(&template_key(&resref));
                let name = recipe_name(data, row.strref, row.label);
                let ingredients = row
                    .ingredients
                    .into_iter()
                    .map(|(tag, need)| IngredientView::ingredient(tag, need, &mut display))
                    .collect();
                RecipeView {
                    id: row.id,
                    name,
                    kind: row.kind,
                    skill: row.skill,
                    product_resref: resref,
                    product_name,
                    product_icon,
                    product_description,
                    product_ability,
                    ingredients,
                }
            })
            .collect(),
        None => Vec::new(),
    };
    handle_message_count_ingredients_message(f, &mut recipes);
    Some(recipes)
}

/// Group header names (`GUICrafting.RecipeTypes.<type>`) for each distinct `RecipeView::kind`, read from
/// `crafting_recipe_types` (table 145): its `StrRef` text, or `"?"` + `Label` when `StrRef` is 0.
pub fn recipe_types(data: Option<&dyn Data>, recipes: &[RecipeView]) -> std::collections::HashMap<i32, String> {
    let Some(data) = data else {
        return std::collections::HashMap::new();
    };
    let mut out = std::collections::HashMap::new();
    for recipe in recipes {
        out.entry(recipe.kind).or_insert_with(|| {
            let strref = crate::tables::crafting_recipe_types::str_ref(data, recipe.kind);
            let label = crate::tables::crafting_recipe_types::label(data, recipe.kind);
            recipe_name(data, strref, label)
        });
    }
    out
}

/// `GUI::GUICrafting::HandleMessage_CountIngredientsMessage` (0x007262D0): each listed ingredient's Have is the party
/// backpack's count of its tag ([`backpack_count`](crate::game::crafting::backpack_count), the craft's own count);
/// HaveAllIngredients follows from the counts ([`RecipeView::have_all`]: the exe sets it 1 per recipe and clears it at
/// an ingredient whose Need is above its Have).
///
/// Not ported: the early return where the party `Inventory`'s backpack (its +8) is null (0x007262F5). Both callers have
/// already returned without the `Inventory` (0x00727738 in OnShow, 0x0072646A in CraftItemMessage), and an `Inventory`
/// always holds its backpack: the craft reads it unchecked (0x0073FF6C). The return value is read by neither caller
/// (0x00727B9E, 0x0072651D).
fn handle_message_count_ingredients_message(f: &Functions<'_>, recipes: &mut [RecipeView]) {
    for i in recipes.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
        i.have = crate::game::crafting::backpack_count(f.game.world, f.game.tables(), &i.tag);
    }
}

#[cfg(test)]
mod tests;
