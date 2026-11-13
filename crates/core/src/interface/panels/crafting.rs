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

impl IngredientView {
    /// `GUI::Ingredient::Ingredient` (0x00725E70): an ingredient of tag `tag` and Need `need`, its Have 0 until counted
    /// (0x007262D0), its Name and Icon empty unless `read_display` (`ItemTemplate::ReadDisplay` 0x007532E0) finds the
    /// template whose resref is the tag made a `CResRef` (0x00A2A2B0: lower case, at most 32 characters) and gives them.
    pub fn ingredient(tag: &str, need: i32, read_display: impl FnOnce(&str) -> Option<(String, String)>) -> Self {
        let (name, icon) = read_display(&crate::world::pool::pool_key(tag)).unwrap_or_default();
        IngredientView {
            tag: tag.to_owned(),
            name,
            icon,
            need,
            have: 0,
        }
    }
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
    /// `GUI::Recipe::AddIngredient` (0x007273C0): a new ingredient of tag `tag` and Need `need`
    /// ([`IngredientView::ingredient`], 0x00725E70) appended to the recipe's ingredients (+0xB0).
    pub fn add_ingredient(
        &mut self,
        tag: &str,
        need: i32,
        read_display: impl FnOnce(&str) -> Option<(String, String)>,
    ) {
        self.ingredients
            .push(IngredientView::ingredient(tag, need, read_display));
    }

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

/// An icon's name: the text before its last '.', all of it where there is none.
pub fn icon_name(icon: &str) -> &str {
    icon.rsplit_once('.').map_or(icon, |(name, _)| name)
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

    /// A template lookup that knows one resref.
    fn display(known: &str) -> impl FnOnce(&str) -> Option<(String, String)> + '_ {
        move |resref| (resref == known).then(|| ("Elfroot".to_owned(), "it_elfroot".to_owned()))
    }

    /// 0x00725E70 copies the tag as given (+0x58): the CResRef is only the lookup's.
    #[test]
    fn an_ingredient_keeps_its_tag_as_given() {
        let i = IngredientView::ingredient("GEN_IM_ElfRoot", 1, display("gen_im_elfroot"));
        assert_eq!(i.tag, "GEN_IM_ElfRoot");
    }

    /// 0x00725E70: Need is the count passed in (+0xC4).
    #[test]
    fn an_ingredients_need_is_its_count() {
        let i = IngredientView::ingredient("elfroot", 3, display("elfroot"));
        assert_eq!(i.need, 3);
    }

    /// 0x00725E70: Have starts at 0 (+0xD4); only CountIngredientsMessage (0x007262D0) counts it.
    #[test]
    fn an_ingredients_have_starts_at_zero() {
        let i = IngredientView::ingredient("elfroot", 2, display("elfroot"));
        assert_eq!(i.have, 0);
    }

    /// 0x00725E70: Name and Icon are the template's, from ReadDisplay (0x007532E0).
    #[test]
    fn an_ingredients_name_and_icon_are_its_templates() {
        let i = IngredientView::ingredient("elfroot", 1, display("elfroot"));
        assert_eq!(i.name, "Elfroot");
        assert_eq!(i.icon, "it_elfroot");
    }

    /// 0x00725E70 looks the template up by the tag made a CResRef (0x00A2A220): lower case, the first RESREF_LEN characters.
    #[test]
    fn an_ingredients_template_is_the_tag_lowercased_and_cut() {
        let i = IngredientView::ingredient("ElfRoot", 1, display("elfroot"));
        assert_eq!(i.name, "Elfroot");
        let long = "A".repeat(crate::world::pool::RESREF_LEN + 5);
        let cut = "a".repeat(crate::world::pool::RESREF_LEN);
        let i = IngredientView::ingredient(&long, 1, display(&cut));
        assert_eq!(i.name, "Elfroot");
        assert_eq!(i.tag, long);
    }

    /// 0x007273C0 pushes one new Ingredient onto the recipe's list (+0xB0) per call.
    #[test]
    fn add_ingredient_adds_one_ingredient() {
        let mut r = RecipeView::default();
        r.add_ingredient("elfroot", 1, display("elfroot"));
        assert_eq!(r.ingredients.len(), 1);
        r.add_ingredient("flask", 2, display("elfroot"));
        assert_eq!(r.ingredients.len(), 2);
    }

    /// 0x007273C0 appends (push_back 0x006F1340): the ingredients keep the order they were added in, after those there.
    #[test]
    fn add_ingredient_appends_at_the_end() {
        let mut r = RecipeView::default();
        r.add_ingredient("elfroot", 1, display("elfroot"));
        r.add_ingredient("flask", 1, display("elfroot"));
        r.add_ingredient("mushroom", 1, display("elfroot"));
        let tags: Vec<&str> = r.ingredients.iter().map(|i| i.tag.as_str()).collect();
        assert_eq!(tags, ["elfroot", "flask", "mushroom"]);
    }

    /// 0x007273C0 hands its tag and count unchanged to the ctor 0x00725E70: the added ingredient is that ctor's.
    #[test]
    fn add_ingredient_builds_it_from_the_tag_and_count_given() {
        let mut r = RecipeView::default();
        r.add_ingredient("ElfRoot", 3, display("elfroot"));
        assert_eq!(
            r.ingredients[0],
            IngredientView::ingredient("ElfRoot", 3, display("elfroot"))
        );
        let i = &r.ingredients[0];
        assert_eq!((i.tag.as_str(), i.need, i.have), ("ElfRoot", 3, 0));
        assert_eq!((i.name.as_str(), i.icon.as_str()), ("Elfroot", "it_elfroot"));
    }

    /// 0x00725E70 builds Name and Icon empty; ReadDisplay writes nothing where no template loads.
    #[test]
    fn an_ingredient_without_a_template_has_no_name_or_icon() {
        let i = IngredientView::ingredient("flask", 1, display("elfroot"));
        assert_eq!((i.name.as_str(), i.icon.as_str()), ("", ""));
        assert_eq!(i.need, 1);
    }

    /// `ItemTemplate::ReadDisplay` (0x007532E0) cuts an Icon at its last '.' (0x00753409), whatever the extension is.
    #[test]
    fn read_display_0x007532e0_cuts_an_icon_at_its_last_dot() {
        assert_eq!(icon_name("it_sword.dds"), "it_sword");
        assert_eq!(icon_name("it_sword.tga"), "it_sword");
        assert_eq!(icon_name("it.sword.dds"), "it.sword");
        assert_eq!(icon_name("it_sword"), "it_sword");
    }
}
