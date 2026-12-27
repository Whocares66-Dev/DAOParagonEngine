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
                kind: 3,
                skill: 100061,
                ingredients: vec![ingredient("elfroot", 1, 2), ingredient("mushroom", 1, 25)],
                ..Default::default()
            },
            RecipeView {
                id: 2,
                name: "?Lyrium Potion".into(),
                kind: 3,
                skill: 100061,
                ingredients: vec![ingredient("elfroot", 1, 2), ingredient("flask", 1, 0)],
                ..Default::default()
            },
        ],
        recipe_types: HashMap::from([(3, "Restorative".into())]),
    }
}

#[test]
fn the_movie_reads_the_recipes() {
    let v = view();
    assert_eq!(get(&v, &["Skill"]).as_deref(), Some("100061"));
    assert_eq!(get(&v, &["RecipeTypes", "3"]).as_deref(), Some("Restorative"));
    assert_eq!(get(&v, &["RecipeTypes", "99"]), None);
    assert_eq!(get(&v, &["Recipes", "0", "Name"]).as_deref(), Some("?Mabari Crunch"));
    let craftable = |n: &str| get(&v, &["Recipes", n, "NumCraftable"]);
    assert_eq!(
        (craftable("0").as_deref(), craftable("1").as_deref()),
        (Some("2"), Some("0"))
    );
    assert_eq!(get(&v, &["Recipes", "0", "HaveAllIngredients"]).as_deref(), Some("1"));
    assert_eq!(get(&v, &["Recipes", "1", "HaveAllIngredients"]).as_deref(), Some("0"));
    assert_eq!(
        get(&v, &["Recipes", "0", "Ingredients", "1", "Have"]).as_deref(),
        Some("25")
    );
    assert_eq!(get(&v, &["Recipes", "2", "ID"]), None);
    assert_eq!(count(&v, RECIPES), Some(2));
    assert_eq!(count(&v, "GUICrafting.Recipes.1.Ingredients"), Some(2));
    assert_eq!(count(&CraftingView::default(), RECIPES), Some(0));
    assert_eq!(count(&v, "Journal.PlotList"), None);
}
