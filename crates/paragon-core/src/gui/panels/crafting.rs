//! The crafting screen as the movie reads it (`GUICrafting.*`): the recipes and their ingredients, a path below them
//! and the lists' sizes. Moved from the app's ui/crafting.rs (#392); the recipes' rules are [`crate::game::crafting`].

mod display;
mod recipes;

use std::collections::HashMap;

pub use display::{BITM_BASE_TABLE, ItemDisplay, TemplateFields, read_display};
pub use recipes::{gui_crafting_on_show, handle_message_count_ingredients_message, recipe_types};

/// One ingredient of a recipe, as the movie reads it (`GUICrafting.Recipes.<i>.Ingredients.<k>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IngredientView {
    pub tag: String,
    pub name: String,
    pub icon: String,
    pub need: i32,
    pub have: i32,
}

/// One recipe the screen lists (`GUICrafting.Recipes.<i>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeView {
    pub id: i32,
    pub name: String,
    pub kind: i32,
    pub skill: i32,
    pub product_resref: String,
    pub product_name: String,
    pub product_icon: String,
    pub product_description: String,
    pub product_ability: i32,
    pub ingredients: Vec<IngredientView>,
}

impl RecipeView {
    /// HaveAllIngredients (0x007262D0): no ingredient's Have below its Need.
    pub fn have_all(&self) -> bool {
        self.ingredients.iter().all(|i| i.have >= i.need)
    }

    /// `NumCraftable`, which the console's list shows beside the name and makes nothing where it is 0
    /// (`RecipeEntry.as`): how many times over the party has the ingredients.
    pub fn craftable(&self) -> i32 {
        let times = |i: &IngredientView| if i.need > 0 { i.have / i.need } else { i32::MAX };
        self.ingredients.iter().map(times).min().unwrap_or(1)
    }
}

/// The scene's `GUICrafting`: its Skill, its Recipes, and the RecipeTypes group headings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CraftingView {
    pub skill: i32,
    pub recipes: Vec<RecipeView>,
    /// `GUICrafting.RecipeTypes.<type>`: group header label from `crafting_recipe_types` (m2da_base 145).
    pub recipe_types: HashMap<i32, String>,
}

const RECIPES: &str = "GUICrafting.Recipes";

/// The scene's Skill, which the movie writes as its tab changes.
pub const SKILL: &str = "GUICrafting.Skill";

/// A path below `GUICrafting`.
pub fn get(view: &CraftingView, rest: &[&str]) -> Option<String> {
    use super::openers::{flag, index};
    match rest {
        ["Skill"] => Some(view.skill.to_string()),
        ["RecipeTypes", n] => n.parse::<i32>().ok().and_then(|k| view.recipe_types.get(&k).cloned()),
        ["Recipes"] => Some(view.recipes.len().to_string()),
        ["Recipes", n, tail @ ..] => {
            let r = view.recipes.get(index(n)?)?;
            match tail {
                ["ID"] => Some(r.id.to_string()),
                ["Name"] => Some(r.name.clone()),
                ["Type"] => Some(r.kind.to_string()),
                ["Skill"] => Some(r.skill.to_string()),
                ["ProductResRef"] => Some(r.product_resref.clone()),
                ["ProductName"] => Some(r.product_name.clone()),
                ["ProductIcon"] => Some(r.product_icon.clone()),
                ["ProductDescription"] => Some(r.product_description.clone()),
                ["ProductAbilityID"] => Some(r.product_ability.to_string()),
                ["NumCraftable"] => Some(r.craftable().to_string()),
                ["HaveAllIngredients"] => Some(flag(r.have_all())),
                ["Ingredients"] => Some(r.ingredients.len().to_string()),
                ["Ingredients", k, field] => {
                    let i = r.ingredients.get(index(k)?)?;
                    match *field {
                        "Name" => Some(i.name.clone()),
                        "Icon" => Some(i.icon.clone()),
                        "Need" => Some(i.need.to_string()),
                        "Have" => Some(i.have.to_string()),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// How many members a crafting list has (`GetNumMembers`), none for another path.
pub fn count(view: &CraftingView, path: &str) -> Option<usize> {
    if path == RECIPES {
        return Some(view.recipes.len());
    }
    let n = path
        .strip_prefix("GUICrafting.Recipes.")?
        .strip_suffix(".Ingredients")?;
    let n: usize = n.parse().ok()?;
    Some(view.recipes.get(n).map_or(0, |r| r.ingredients.len()))
}

#[cfg(test)]
mod tests;
