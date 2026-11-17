//! The crafting screen as the movie reads it (`GUICrafting.*`): the recipes and their ingredients, a path below them and the lists'
//! sizes. Moved from the app's ui/crafting.rs (#392); the recipes' rules are [`crate::game::crafting`].

use crate::game::crafting::{RecipeRow, recipe_row};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;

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

/// The worksheet table of bitm_base, whose `DefaultIcon` `ReadDisplay` reads (the table id pushed at 0x00753473 for
/// `CRules::GetString` 0x00A2CC40).
pub const BITM_BASE_TABLE: i32 = 6;

/// The fields of an item template (.uti) that `ItemTemplate::ReadDisplay` (0x007532E0) reads, each `None` where the
/// template lacks it: Icon, BaseItem, the text of LocalizedName and of Description, AbilityID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateFields {
    pub icon: Option<String>,
    pub base_item: Option<i32>,
    pub localized_name: Option<String>,
    pub description: Option<String>,
    pub ability_id: Option<i32>,
}

/// What `ReadDisplay` writes back to its caller: a name, an icon, a description and an ability.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemDisplay {
    pub name: String,
    pub icon: String,
    pub description: String,
    pub ability: i32,
}

/// A template's icon as `ReadDisplay` (0x007532E0) gives it: its Icon cut at the last '.' (0x00753411, 0x00753420)
/// where present and not empty (0x007533FD, 0x00753404); else `default_icon` (bitm_base's DefaultIcon) of its own
/// BaseItem, 0 where it has none (0x0075344A), empty where that gives nothing.
pub fn template_icon(
    icon: Option<&str>,
    base_item: Option<i32>,
    default_icon: impl FnOnce(i32) -> Option<String>,
) -> String {
    match icon.filter(|i| !i.is_empty()) {
        Some(i) => icon_name(i).to_owned(),
        None => default_icon(base_item.unwrap_or(0)).unwrap_or_default(),
    }
}

/// `ItemTemplate::ReadDisplay` (0x007532E0): with no template loaded (0x0075338C) nothing is written. Else the icon is
/// always written ([`template_icon`], 0x0075347F); the name, the description and the ability only where the template has
/// LocalizedName (0x0075351B), Description (0x007535BE) and AbilityID (0x007535F0); the caller's values stay otherwise.
pub fn read_display(
    template: Option<&TemplateFields>,
    default_icon: impl FnOnce(i32) -> Option<String>,
    out: &mut ItemDisplay,
) {
    let Some(t) = template else {
        return;
    };
    out.icon = template_icon(t.icon.as_deref(), t.base_item, default_icon);
    if let Some(name) = &t.localized_name {
        out.name = name.clone();
    }
    if let Some(description) = &t.description {
        out.description = description.clone();
    }
    if let Some(ability) = t.ability_id {
        out.ability = ability;
    }
}

/// The recipe's Name as the screen shows it (0x007276E0): for a StrRef not 0 its text (`LocString` 0x004D1C70, `GetText`
/// 0x004D1EB0 at 0x0072787B; empty where the talk table has none), else "?" (0xAEC7B4) and the Label (0x004C35F0).
pub fn recipe_name(data: &dyn Data, row: &RecipeRow) -> String {
    if row.strref != 0 {
        return data.string(row.strref).unwrap_or_default();
    }
    format!("?{}", row.label)
}

/// The rows the screen lists: each known recipe's, in the order known, whose Type is not 0 (0x007276E0: `CMP [ESP+0x1C], 0`
/// at 0x007279C9 tests the Type read at 0x007278E3; a row the table lacks leaves it 0).
pub fn listed(data: &dyn Data, world: &World) -> Vec<RecipeRow> {
    world
        .recipes
        .iter()
        .filter_map(|&id| recipe_row(data, id))
        .filter(|r| r.kind != 0)
        .collect()
}

/// A recipe's ProductResRef: ItemCreated less its last 4 characters (`ECString::Left(size - 4)` at 0x00727A09, the ".uti");
/// shorter than that, whole, as the substring's clamp leaves it.
pub fn product_resref(item_created: &str) -> String {
    let n = item_created.chars().count();
    if n < 4 {
        return item_created.to_owned();
    }
    item_created.chars().take(n - 4).collect()
}

/// `GUI::GUICrafting::OnShow` (0x007276E0): the screen's recipes. None without the party's `Inventory` (+0x20C,
/// 0x00727738). Else, the known list not empty (0x00640330) and crafting_recipes there, one `Recipe` (ctor 0x00726BE0) per
/// [`listed`] row: ID, Type, Skill, Name ([`recipe_name`]), ProductResRef ([`product_resref`]) and the product's display
/// (`ReadDisplay` 0x007532E0 of the ProductResRef made a `CResRef`, `display`), then an Ingredient per count above 0
/// (0x007273C0, its Name and Icon `display`'s of its tag's template). Then the counts (`CountIngredientsMessage`
/// 0x007262D0): each ingredient's Have the backpack's count of its tag.
pub fn gui_crafting_on_show(
    f: &Functions<'_>,
    mut display: impl FnMut(&str) -> ItemDisplay,
) -> Option<Vec<RecipeView>> {
    use {ItemDisplay, RecipeView};
    f.world.get(f.world.party())?;
    let mut recipes: Vec<RecipeView> = match f.data {
        Some(data) => listed(data, f.world)
            .into_iter()
            .map(|row| {
                let resref = product_resref(&row.product);
                let ItemDisplay {
                    name: product_name,
                    icon: product_icon,
                    description: product_description,
                    ability: product_ability,
                } = display(&crate::world::pool::pool_key(&resref));
                let mut recipe = RecipeView {
                    id: row.id,
                    name: recipe_name(data, &row),
                    kind: row.kind,
                    skill: row.skill,
                    product_resref: resref,
                    product_name,
                    product_icon,
                    product_description,
                    product_ability,
                    ingredients: Vec::new(),
                };
                for (tag, need) in &row.ingredients {
                    recipe.add_ingredient(tag, *need, |key| {
                        let d = display(key);
                        Some((d.name, d.icon))
                    });
                }
                recipe
            })
            .collect(),
        None => Vec::new(),
    };
    handle_message_count_ingredients_message(f, &mut recipes);
    Some(recipes)
}

/// `GUI::GUICrafting::HandleMessage_CountIngredientsMessage` (0x007262D0): each listed ingredient's Have is the party
/// backpack's count of its tag ([`Functions::backpack_count`], the craft's own count); HaveAllIngredients follows from the counts
/// ([`RecipeView::have_all`](RecipeView::have_all): the exe sets it 1 per recipe and
/// clears it at an ingredient whose Need is above its Have).
///
/// Not ported: the early return where the party `Inventory`'s backpack (its +8) is null (0x007262F5). Both callers have
/// already returned without the `Inventory` (0x00727738 in OnShow, 0x0072646A in CraftItemMessage), and an `Inventory`
/// always holds its backpack: the craft reads it unchecked (0x0073FF6C). The return value is read by neither caller
/// (0x00727B9E, 0x0072651D).
pub fn handle_message_count_ingredients_message(f: &Functions<'_>, recipes: &mut [RecipeView]) {
    for i in recipes.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
        i.have = f.backpack_count(&i.tag);
    }
}

/// `DragonAgeGUISystem::HandleMessage_ShowCraftingGUIMessage` (0x0060B300): ShowCraftingGUI's skill (`request`, taken)
/// becomes the crafting scene's Skill (+0xC0, slot +0x54, set first whatever the scene's state); where the scene is shown
/// (+0xBC, `shown` its Skill) that is all, else the full-screen GUI `Crafting` is opened with it: the skill to open with,
/// `None` where there is no request or the screen is up.
pub fn handle_message_show_crafting_gui_message(request: &mut Option<i32>, shown: Option<&mut i32>) -> Option<i32> {
    let skill = request.take()?;
    match shown {
        Some(scene_skill) => {
            *scene_skill = skill;
            None
        }
        None => Some(skill),
    }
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

    fn fields() -> TemplateFields {
        TemplateFields {
            icon: Some("it_sword.dds".into()),
            base_item: Some(3),
            localized_name: Some("Longsword".into()),
            description: Some("A blade.".into()),
            ability_id: Some(7),
        }
    }

    fn callers() -> ItemDisplay {
        ItemDisplay {
            name: "old name".into(),
            icon: "old icon".into(),
            description: "old text".into(),
            ability: 9,
        }
    }

    fn no_default(_: i32) -> Option<String> {
        None
    }

    /// 0x0075338C: no template loaded, nothing written.
    #[test]
    fn read_display_writes_nothing_without_a_template() {
        let mut out = callers();
        read_display(None, |_| Some("bitm".into()), &mut out);
        assert_eq!(out, callers());
    }

    /// 0x00753411, 0x00753420: a present Icon is cut before its last '.'.
    #[test]
    fn read_display_gives_the_icon_cut_at_its_last_dot() {
        let mut out = callers();
        let t = TemplateFields {
            icon: Some("it.sword.tga".into()),
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.icon, "it.sword");
    }

    /// Left of rfind's npos keeps the whole Icon.
    #[test]
    fn read_display_gives_an_icon_without_a_dot_whole() {
        let mut out = callers();
        let t = TemplateFields {
            icon: Some("it_sword".into()),
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.icon, "it_sword");
    }

    /// 0x007533FD, 0x00753404, 0x00753475: an absent or empty Icon gives bitm_base's DefaultIcon of the BaseItem.
    #[test]
    fn read_display_gives_bitm_bases_icon_for_an_absent_or_empty_icon() {
        for icon in [None, Some(String::new())] {
            let mut out = callers();
            let t = TemplateFields { icon, ..fields() };
            let mut asked = None;
            read_display(
                Some(&t),
                |b| {
                    asked = Some(b);
                    Some("bitm_icon".into())
                },
                &mut out,
            );
            assert_eq!(out.icon, "bitm_icon");
            assert_eq!(asked, Some(3));
        }
    }

    /// A present Icon is used and bitm_base is not asked.
    #[test]
    fn read_display_asks_bitm_base_only_without_an_icon() {
        let mut out = callers();
        let mut asked = false;
        read_display(
            Some(&fields()),
            |_| {
                asked = true;
                Some("bitm_icon".into())
            },
            &mut out,
        );
        assert_eq!(out.icon, "it_sword");
        assert!(!asked);
    }

    /// 0x0075344A: ReadFieldINT's default 0 for a template without BaseItem.
    #[test]
    fn read_display_looks_up_base_item_zero_without_a_base_item() {
        let t = TemplateFields {
            icon: None,
            base_item: None,
            ..fields()
        };
        let mut asked = None;
        read_display(
            Some(&t),
            |b| {
                asked = Some(b);
                None
            },
            &mut callers(),
        );
        assert_eq!(asked, Some(0));
    }

    /// 0x0075347F: the icon is written even when it comes out empty.
    #[test]
    fn read_display_always_writes_the_icon() {
        let mut out = callers();
        let t = TemplateFields { icon: None, ..fields() };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.icon, "");
    }

    /// 0x0075351B: LocalizedName's text, only where present.
    #[test]
    fn read_display_writes_the_name_only_where_present() {
        let mut out = callers();
        read_display(Some(&fields()), no_default, &mut out);
        assert_eq!(out.name, "Longsword");
        let mut out = callers();
        let t = TemplateFields {
            localized_name: None,
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.name, "old name");
    }

    /// 0x0075351B, 0x007535BE: the flag is the field's presence, not its text: a present LocString whose text comes
    /// out empty (`LocString::GetText` 0x004D1EB0) still replaces the caller's.
    #[test]
    fn read_display_writes_a_present_text_that_is_empty() {
        let mut out = callers();
        let t = TemplateFields {
            localized_name: Some(String::new()),
            description: Some(String::new()),
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!((out.name.as_str(), out.description.as_str()), ("", ""));
    }

    /// 0x007535BE: Description's text, only where present.
    #[test]
    fn read_display_writes_the_description_only_where_present() {
        let mut out = callers();
        read_display(Some(&fields()), no_default, &mut out);
        assert_eq!(out.description, "A blade.");
        let mut out = callers();
        let t = TemplateFields {
            description: None,
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.description, "old text");
    }

    /// 0x007535F0: AbilityID, only where present.
    #[test]
    fn read_display_writes_the_ability_only_where_present() {
        let mut out = callers();
        read_display(Some(&fields()), no_default, &mut out);
        assert_eq!(out.ability, 7);
        let mut out = callers();
        let t = TemplateFields {
            ability_id: None,
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(out.ability, 9);
    }
}

/// The screen's recipe list built from the known recipes and the backpack (`GUI::GUICrafting::OnShow` 0x007276E0 and
/// `HandleMessage_CountIngredientsMessage` 0x007262D0), and the open's request.
#[cfg(test)]
mod screen_tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// 0x00640330: a known-recipe list with no buffer (begin null) is empty; the screen (0x007276E0) lists nothing.
    #[test]
    fn a_list_never_given_a_buffer_lists_nothing() {
        let world = World::default();
        assert!(world.recipes.is_empty());
        assert!(listed(&rows(), &world).is_empty());
    }

    /// 0x00640330: a list with a buffer but no element (end equal to begin) is empty too; the screen lists nothing.
    #[test]
    fn a_list_emptied_of_its_recipes_lists_nothing() {
        let mut world = World::default();
        world.recipes = vec![1];
        world.recipes.clear();
        assert!(world.recipes.capacity() > 0);
        assert!(listed(&rows(), &world).is_empty());
    }

    /// 0x00640330: a list holding one recipe is not empty, so the screen goes on to list it.
    #[test]
    fn a_list_of_one_known_recipe_lists_it() {
        let mut world = World::default();
        world.recipes = vec![1];
        let listed = listed(&rows(), &world);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 1);
        assert_eq!(listed[0].product, "Poultice.uti");
    }

    /// 0x0060B300: the skill is set on the scene (0x0060B34D) before the shown test (0x0060B34F), so a shown screen's
    /// Skill becomes the new one.
    #[test]
    fn show_crafting_gui_message_sets_a_shown_screens_skill() {
        let mut request = Some(7);
        let mut scene_skill = 3;
        handle_message_show_crafting_gui_message(&mut request, Some(&mut scene_skill));
        assert_eq!(scene_skill, 7);
        assert_eq!(request, None, "the request is taken");
    }

    /// 0x0060B300: a scene not shown (+0xBC clear) opens the full-screen GUI `Crafting` (0x0060B358-0x0060B384) with the
    /// skill as its Skill.
    #[test]
    fn show_crafting_gui_message_opens_the_screen_when_not_shown() {
        let mut request = Some(7);
        assert_eq!(handle_message_show_crafting_gui_message(&mut request, None), Some(7));
        assert_eq!(request, None);
    }

    /// 0x0060B300: a shown scene (`JNZ` at 0x0060B356) is not opened again: the answer is no open.
    #[test]
    fn show_crafting_gui_message_does_not_reopen_a_shown_screen() {
        let mut request = Some(7);
        let mut scene_skill = 3;
        assert_eq!(
            handle_message_show_crafting_gui_message(&mut request, Some(&mut scene_skill)),
            None
        );
    }

    /// Without a request (no ShowCraftingGUI sent) nothing is opened and a shown Skill stays as it is.
    #[test]
    fn show_crafting_gui_message_without_a_request_does_nothing() {
        let mut request = None;
        let mut scene_skill = 3;
        assert_eq!(
            handle_message_show_crafting_gui_message(&mut request, Some(&mut scene_skill)),
            None
        );
        assert_eq!(scene_skill, 3);
        assert_eq!(handle_message_show_crafting_gui_message(&mut request, None), None);
    }

    /// crafting_recipes for the OnShow tests. Row 1: Type 3, Skill 100061, StrRef 0, Label "Poultice", ingredients
    /// elfroot ×1, flask ×0, trigger ×-1, Flask ×2, ItemCreated "Poultice.uti". Row 2: Type 0. Row 3: Type 4, StrRef 7
    /// ("Salve"), no ItemCreated. Row 4: Type 5, StrRef 9 (no text), ItemCreated "ab".
    fn rows() -> crate::test_support::Fixture {
        use crate::test_support::{ANY_COLUMN, Fixture, Strings, TableRows};
        const R: i32 = crate::game::crafting::TABLE_RECIPES;
        const RECIPES: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (R, "Type", 1, 3),
                (R, "Type", 2, 0),
                (R, "Type", 3, 4),
                (R, "Type", 4, 5),
                (R, "Skill", 1, 100062),
                (R, "Skill", 2, 100063),
                (R, "Skill", 3, 100064),
                (R, "Skill", 4, 100065),
                (R, "StrRef", 3, 7),
                (R, "StrRef", 4, 9),
                (R, "Count1", 1, 1),
                (R, "Count2", 1, 0),
                (R, "Count3", 1, -1),
                (R, "Count4", 1, 2),
                (R, ANY_COLUMN, 1, 0),
                (R, ANY_COLUMN, 2, 0),
                (R, ANY_COLUMN, 3, 0),
                (R, ANY_COLUMN, 4, 0),
            ],
            strings: &[
                (R, "Label", 1, "Poultice"),
                (R, "Label", 2, "Other"),
                (R, "Label", 3, "Other"),
                (R, "Label", 4, "Other"),
                (R, "Ingredient1", 1, "elfroot"),
                (R, "Ingredient2", 1, "flask"),
                (R, "Ingredient3", 1, "trigger"),
                (R, "Ingredient4", 1, "Flask"),
                (R, "ItemCreated", 1, "Poultice.uti"),
                (R, "ItemCreated", 2, "x.uti"),
                (R, "ItemCreated", 4, "ab"),
                (R, ANY_COLUMN, 1, ""),
                (R, ANY_COLUMN, 2, ""),
                (R, ANY_COLUMN, 3, ""),
                (R, ANY_COLUMN, 4, ""),
            ],
            ..crate::test_support::Tables::NONE
        };
        Fixture::default()
            .tables(TableRows::default().with(&RECIPES))
            .strings(Strings::default().string(7, "Salve"))
    }

    /// A display that names what it was asked for.
    fn named(key: &str) -> ItemDisplay {
        ItemDisplay {
            name: format!("N:{key}"),
            icon: format!("I:{key}"),
            description: format!("D:{key}"),
            ability: 5,
        }
    }

    /// OnShow's recipes over `rows()` with `known` the known list.
    fn shown(known: Vec<i32>) -> Option<Vec<RecipeView>> {
        let data = rows();
        let mut world = World::default();
        world.recipes = known;
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        gui_crafting_on_show(&f, named)
    }

    /// A non-stacking item of `tag` in the party's backpack.
    fn carry(w: &mut World, tag: &str) {
        let party = w.party();
        let i = w.add(
            ObjectType::Item,
            tag,
            tag,
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.owner = party;
        w.get_mut(i).unwrap().item = Some(data);
        w.get_mut(party).unwrap().inventory.push(i);
    }

    /// 0x00727738: without the party's `Inventory` nothing is built.
    #[test]
    fn on_show_without_the_party_builds_nothing() {
        let mut world = World::default();
        world.recipes = vec![1];
        let party = world.party();
        world.destroy(party);
        let data = rows();
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        assert_eq!(gui_crafting_on_show(&f, named), None);
    }

    /// 0x00640330: an empty known list lists nothing (and goes on to the counts, 0x00727B72).
    #[test]
    fn on_show_with_no_known_recipe_lists_nothing() {
        assert_eq!(shown(Vec::new()), Some(Vec::new()));
    }

    /// 0x00727796-0x00727B6C: one Recipe per known id that is listed, in the order known.
    #[test]
    fn on_show_lists_in_the_order_known() {
        let ids: Vec<i32> = shown(vec![4, 1, 3]).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [4, 1, 3]);
    }

    /// 0x007279C9: a row of Type 0 is left out; one with a Type is listed even with no ItemCreated; an id the table lacks
    /// reads Type 0.
    #[test]
    fn on_show_lists_a_row_by_its_type_not_its_product() {
        let ids: Vec<i32> = shown(vec![2, 3, 99]).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [3]);
    }

    /// 0x00727A21-0x00727A23: the Recipe's ID is the known id, Type and Skill the row's.
    #[test]
    fn on_show_gives_the_id_type_and_skill() {
        let r = &shown(vec![1, 3]).unwrap();
        assert_eq!((r[0].id, r[0].kind, r[0].skill), (1, 3, 100062));
        assert_eq!((r[1].id, r[1].kind, r[1].skill), (3, 4, 100064));
    }

    /// 0x00727865: a StrRef of 0 is "?" and the Label; another is its text (0x0072787B), empty where the talk table has none.
    #[test]
    fn on_show_names_a_recipe_by_its_strref_or_label() {
        let names: Vec<String> = shown(vec![1, 3, 4]).unwrap().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["?Poultice", "Salve", ""]);
    }

    /// 0x00727A09: ProductResRef is ItemCreated less its last 4 characters, whatever they are.
    #[test]
    fn on_show_cuts_the_last_four_characters_of_item_created() {
        assert_eq!(shown(vec![1]).unwrap()[0].product_resref, "Poultice");
        assert_eq!(product_resref("sword.utx"), "sword");
        assert_eq!(product_resref(""), "");
    }

    /// 0x00727203, 0x00727239: the product's display is ReadDisplay's of the ProductResRef made a CResRef (lower case).
    #[test]
    fn on_show_reads_the_products_template_by_its_resref() {
        let r = &shown(vec![1]).unwrap()[0];
        assert_eq!(r.product_name, "N:poultice");
        assert_eq!(r.product_icon, "I:poultice");
        assert_eq!(r.product_description, "D:poultice");
        assert_eq!(r.product_ability, 5);
    }

    /// 0x00727A5D-0x00727AB8: an Ingredient per count above 0, in column order, its tag as the table has it and its Need
    /// the count; the template is the tag's CResRef.
    #[test]
    fn on_show_adds_an_ingredient_per_count_above_zero() {
        let r = &shown(vec![1]).unwrap()[0];
        let got: Vec<(&str, i32, &str)> = r
            .ingredients
            .iter()
            .map(|i| (i.tag.as_str(), i.need, i.name.as_str()))
            .collect();
        assert_eq!(got, [("elfroot", 1, "N:elfroot"), ("Flask", 2, "N:flask")]);
        assert!(shown(vec![3]).unwrap()[0].ingredients.is_empty());
    }

    /// 0x00727B99: after the list is built each ingredient's Have is the backpack's count of its tag, compared exactly.
    #[test]
    fn on_show_counts_each_ingredient_in_the_backpack() {
        let mut world = World::default();
        world.recipes = vec![1];
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        carry(&mut world, "flask");
        carry(&mut world, "Flask");
        let data = rows();
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        let r = &gui_crafting_on_show(&f, named).unwrap()[0];
        let have: Vec<i32> = r.ingredients.iter().map(|i| i.have).collect();
        assert_eq!(have, [2, 1]);
        assert!(!r.have_all(), "1 Flask of 2");
    }

    /// Recipes of the given (tag, Need) ingredients, every Have 0 as built (0x00725E70).
    fn recipes(of: &[&[(&str, i32)]]) -> Vec<RecipeView> {
        of.iter()
            .map(|ingredients| {
                let mut r = RecipeView::default();
                for (tag, need) in *ingredients {
                    r.add_ingredient(tag, *need, |_| None);
                }
                r
            })
            .collect()
    }

    fn haves(r: &[RecipeView]) -> Vec<Vec<i32>> {
        r.iter()
            .map(|r| r.ingredients.iter().map(|i| i.have).collect())
            .collect()
    }

    /// Every ingredient of every recipe gets the backpack's count of its tag (0x007615F0), a tag not held 0.
    #[test]
    fn count_ingredients_message_counts_every_ingredient_of_every_recipe() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        carry(&mut world, "flask");
        let f = Functions::new(&mut world);
        let mut r = recipes(&[&[("elfroot", 1), ("flask", 1)], &[("trigger", 1), ("elfroot", 5)]]);
        handle_message_count_ingredients_message(&f, &mut r);
        assert_eq!(haves(&r), vec![vec![2, 1], vec![0, 2]]);
    }

    /// HaveAllIngredients is cleared only where a Need is strictly above its Have: a Have equal to its Need keeps it 1.
    #[test]
    fn count_ingredients_message_have_all_unless_a_need_is_above_its_have() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        let f = Functions::new(&mut world);
        let mut r = recipes(&[&[("elfroot", 2)], &[("elfroot", 3)], &[("elfroot", 1), ("flask", 1)]]);
        handle_message_count_ingredients_message(&f, &mut r);
        let all: Vec<bool> = r.iter().map(|r| r.have_all()).collect();
        assert_eq!(all, [true, false, false]);
    }

    /// A recipe with no ingredients keeps HaveAllIngredients 1: it is set before the (empty) inner loop.
    #[test]
    fn count_ingredients_message_a_recipe_without_ingredients_has_all() {
        let mut world = World::default();
        let f = Functions::new(&mut world);
        let mut r = recipes(&[&[]]);
        handle_message_count_ingredients_message(&f, &mut r);
        assert!(r[0].have_all());
    }

    /// Each call counts afresh: after the backpack changes, a second call gives the new counts and HaveAllIngredients from
    /// them (as after the craft, 0x00726518).
    #[test]
    fn count_ingredients_message_counts_afresh_on_each_call() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        let mut r = recipes(&[&[("elfroot", 1)]]);
        handle_message_count_ingredients_message(&Functions::new(&mut world), &mut r);
        assert!(r[0].have_all());
        let party = world.party();
        world.get_mut(party).unwrap().inventory.clear();
        handle_message_count_ingredients_message(&Functions::new(&mut world), &mut r);
        assert_eq!(haves(&r), vec![vec![0]]);
        assert!(!r[0].have_all());
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        handle_message_count_ingredients_message(&Functions::new(&mut world), &mut r);
        assert_eq!(haves(&r), vec![vec![2]]);
        assert!(r[0].have_all());
    }

    /// Only Have is written (the ingredient's +0xD4): with every Have put back, the recipes are as they were before the
    /// call, their tags, Needs, order and number.
    #[test]
    fn count_ingredients_message_changes_only_have() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        carry(&mut world, "flask");
        let f = Functions::new(&mut world);
        let mut r = recipes(&[&[("elfroot", 3), ("flask", 1)], &[], &[("flask", 2)]]);
        r[0].id = 7;
        r[2].name = "Salve".to_owned();
        let before = r.clone();
        handle_message_count_ingredients_message(&f, &mut r);
        assert_eq!(haves(&r), vec![vec![1, 1], vec![], vec![1]]);
        for i in r.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
            i.have = 0;
        }
        assert_eq!(r, before);
    }
}
