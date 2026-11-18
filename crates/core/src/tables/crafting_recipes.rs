//! crafting_recipes (m2da_base 144, Crafting Recipes): one row a recipe the party may learn and craft
//! (`GUI::GUICrafting::OnShow` 0x007276E0, `Inventory::CraftRecipe` 0x0073FE00).

use super::table;
use crate::world::game::Data;

table! { crafting_recipes = 144 {
    /// The ability a recipe's maker needs. A recipe row is one that has it: the crafting screen's reader of a row
    /// (`recipe_row`) answers no recipe where it is absent, so it answers none.
    skill: Int "Skill" 0xE436D882, absent by reader;
    /// The recipe's label; empty where absent.
    label: Text "Label" 0xB49CA166, absent "";
    /// The talk table's string of the recipe's name; 0 where absent.
    str_ref: Int "StrRef" 0x406341BE, absent 0;
    /// The recipe's group on the screen, a row of crafting_recipe_types; 0 where absent.
    r#type: Int "Type" 0x12A02374, absent 0;
    /// The template of what the recipe makes; empty where absent (`Inventory::CraftRecipe` 0x0073FE00).
    item_created: Text "ItemCreated" 0x781EA8E1, absent "";
    /// The tag of the first ingredient; empty where absent.
    ingredient1: Text "Ingredient1" 0xAA61C415, absent "";
    /// How many of the first ingredient; 0 where absent, no such ingredient.
    count1: Int "Count1" 0xF0BBE6CD, absent 0;
    ingredient2: Text "Ingredient2" 0x814C97D6, absent "";
    count2: Int "Count2" 0xDB96B50E, absent 0;
    ingredient3: Text "Ingredient3" 0x9857A697, absent "";
    count3: Int "Count3" 0xC28D844F, absent 0;
    ingredient4: Text "Ingredient4" 0xD7163050, absent "";
    count4: Int "Count4" 0x8DCC1288, absent 0;
} }

/// A recipe's four ingredient columns in their order, each (tag, count), as `Inventory::CraftRecipe` 0x0073FE00 walks
/// them.
pub fn ingredients(tables: &dyn Data, row: i32) -> [(String, i32); 4] {
    [
        (ingredient1(tables, row), count1(tables, row)),
        (ingredient2(tables, row), count2(tables, row)),
        (ingredient3(tables, row), count3(tables, row)),
        (ingredient4(tables, row), count4(tables, row)),
    ]
}
