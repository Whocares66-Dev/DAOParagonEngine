//! crafting_recipe_types (m2da_base 145, Crafting Recipes Types): one row a recipe group heading shown on the crafting
//! screen (`GUICrafting.RecipeTypes.<type>`, `crafting.gfx`'s `MakeGroupInitFunc`).

use super::table;

table! { crafting_recipe_types = 145 {
    /// The recipe group's fallback label; empty where absent.
    label: Text "Label" 0xB49CA166, absent "";
    /// The talk table's string of the recipe group's heading; 0 where absent.
    str_ref: Int "StrRef" 0x406341BE, absent 0;
} }
