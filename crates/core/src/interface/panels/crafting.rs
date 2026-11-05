//! The crafting screen as the movie reads it (`GUICrafting.*`): the recipes and their ingredients, a path below them and the lists'
//! sizes. Moved from the app's ui/crafting.rs (#392); the recipes' rules are [`crate::crafting`].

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
}

/// The scene's `GUICrafting`: its Skill and its Recipes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CraftingView {
    pub skill: i32,
    pub recipes: Vec<RecipeView>,
}

pub const RECIPES: &str = "GUICrafting.Recipes";

/// A path below `GUICrafting`.
pub fn get(view: &CraftingView, rest: &[&str]) -> Option<String> {
    match rest {
        ["Skill"] => Some(view.skill.to_string()),
        ["Recipes"] => Some(view.recipes.len().to_string()),
        ["Recipes", n, tail @ ..] => {
            let r = view.recipes.get(n.parse::<usize>().ok()?)?;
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
                ["HaveAllIngredients"] => Some(u8::from(r.have_all()).to_string()),
                ["Ingredients"] => Some(r.ingredients.len().to_string()),
                ["Ingredients", k, field] => {
                    let i = r.ingredients.get(k.parse::<usize>().ok()?)?;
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
pub fn count(view: Option<&CraftingView>, path: &str) -> Option<usize> {
    if path == RECIPES {
        return Some(view.map_or(0, |v| v.recipes.len()));
    }
    let n = path
        .strip_prefix("GUICrafting.Recipes.")?
        .strip_suffix(".Ingredients")?;
    let n: usize = n.parse().ok()?;
    Some(view.and_then(|v| v.recipes.get(n)).map_or(0, |r| r.ingredients.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> CraftingView {
        let ingredient = |tag: &str, need, have| IngredientView {
            tag: tag.into(),
            name: tag.into(),
            need,
            have,
            ..Default::default()
        };
        CraftingView {
            skill: 100061,
            recipes: vec![
                RecipeView {
                    id: 1,
                    name: "?Mabari Crunch".into(),
                    skill: 100061,
                    ingredients: vec![ingredient("elfroot", 1, 2), ingredient("mushroom", 1, 25)],
                    ..Default::default()
                },
                RecipeView {
                    id: 2,
                    skill: 100061,
                    ingredients: vec![ingredient("elfroot", 1, 2), ingredient("flask", 1, 0)],
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn the_movie_reads_the_recipes() {
        let v = view();
        assert_eq!(get(&v, &["Skill"]).as_deref(), Some("100061"));
        assert_eq!(get(&v, &["Recipes", "0", "Name"]).as_deref(), Some("?Mabari Crunch"));
        assert_eq!(get(&v, &["Recipes", "0", "HaveAllIngredients"]).as_deref(), Some("1"));
        assert_eq!(get(&v, &["Recipes", "1", "HaveAllIngredients"]).as_deref(), Some("0"));
        assert_eq!(
            get(&v, &["Recipes", "0", "Ingredients", "1", "Have"]).as_deref(),
            Some("25")
        );
        assert_eq!(get(&v, &["Recipes", "2", "ID"]), None);
        assert_eq!(count(Some(&v), RECIPES), Some(2));
        assert_eq!(count(Some(&v), "GUICrafting.Recipes.1.Ingredients"), Some(2));
        assert_eq!(count(None, RECIPES), Some(0));
        assert_eq!(count(Some(&v), "Journal.PlotList"), None);
    }
}
