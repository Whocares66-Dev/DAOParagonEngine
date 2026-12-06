//! The crafting screen as the movie reads it (`GUICrafting.*`): the recipes and their ingredients, a path below them
//! and the lists' sizes. Moved from the app's ui/crafting.rs (#392); the recipes' rules are [`crate::game::crafting`].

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
    /// template whose resref is the tag made a `CResRef` (0x00A2A2B0: lower case, at most 32 characters) and gives
    /// them.
    fn ingredient(tag: &str, need: i32, read_display: impl FnOnce(&str) -> Option<(String, String)>) -> Self {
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

const RECIPES: &str = "GUICrafting.Recipes";

/// The scene's Skill, which the movie writes as its tab changes.
pub const SKILL: &str = "GUICrafting.Skill";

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

/// An icon's name: the text before its last '.', all of it where there is none.
fn icon_name(icon: &str) -> &str {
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
fn template_icon(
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
/// always written (`template_icon`, 0x0075347F); the name, the description and the ability only where the template has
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

/// The recipe's Name as the screen shows it (0x007276E0): for a StrRef not 0 its text (`LocString` 0x004D1C70,
/// `GetText` 0x004D1EB0 at 0x0072787B; empty where the talk table has none), else "?" (0xAEC7B4) and the Label
/// (0x004C35F0).
fn recipe_name(data: &dyn Data, row: &RecipeRow) -> String {
    if row.strref != 0 {
        return data.string(row.strref).unwrap_or_default();
    }
    format!("?{}", row.label)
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
fn product_resref(item_created: &str) -> String {
    let n = item_created.chars().count();
    if n < 4 {
        return item_created.to_owned();
    }
    item_created.chars().take(n - 4).collect()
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
                    recipe.ingredients.push(IngredientView::ingredient(tag, *need, |key| {
                        let d = display(key);
                        Some((d.name, d.icon))
                    }));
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
mod tests {
    use super::*;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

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
        assert_eq!(count(&v, RECIPES), Some(2));
        assert_eq!(count(&v, "GUICrafting.Recipes.1.Ingredients"), Some(2));
        assert_eq!(count(&CraftingView::default(), RECIPES), Some(0));
        assert_eq!(count(&v, "Journal.PlotList"), None);
    }

    /// A template lookup that knows one resref.
    fn display(known: &str) -> impl FnOnce(&str) -> Option<(String, String)> + '_ {
        move |resref| (resref == known).then(|| ("Elfroot".to_owned(), "it_elfroot".to_owned()))
    }

    /// `GUI::Ingredient::Ingredient` 0x00725E70 copies the tag as given (+0x58), the CResRef being only the lookup's,
    /// which is the tag lower-cased and cut to the first RESREF_LEN characters (0x00A2A220); Need is the count passed
    /// in (+0xC4); Have starts at 0 (+0xD4), only `CountIngredientsMessage` (0x007262D0) counts it; Name and Icon are
    /// the template's, from `ReadDisplay` (0x007532E0), and empty where no template loads.
    #[test]
    fn ingredient_0x00725e70_copies_the_tag_and_count_and_reads_the_template_by_its_resref() {
        let i = IngredientView::ingredient("GEN_IM_ElfRoot", 3, display("gen_im_elfroot"));
        assert_eq!((i.tag.as_str(), i.need, i.have), ("GEN_IM_ElfRoot", 3, 0));
        assert_eq!((i.name.as_str(), i.icon.as_str()), ("Elfroot", "it_elfroot"));

        let long = "A".repeat(crate::world::pool::RESREF_LEN + 5);
        let cut = "a".repeat(crate::world::pool::RESREF_LEN);
        let i = IngredientView::ingredient(&long, 1, display(&cut));
        assert_eq!(i.name, "Elfroot");
        assert_eq!(i.tag, long);

        let i = IngredientView::ingredient("flask", 1, display("elfroot"));
        assert_eq!((i.name.as_str(), i.icon.as_str()), ("", ""));
        assert_eq!(i.need, 1);
    }

    /// `ItemTemplate::ReadDisplay` (0x007532E0) cuts an Icon at its last '.' (0x00753409, 0x00753411, 0x00753420),
    /// whatever the extension is, and keeps one without a dot whole (rfind's npos).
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

    /// `ItemTemplate::ReadDisplay` 0x007532E0 writes nothing with no template loaded (0x0075338C). A present Icon is
    /// cut before its last '.' (0x00753411, 0x00753420), and bitm_base is not asked. An absent or empty Icon
    /// (0x007533FD, 0x00753404, 0x00753475) gives bitm_base's DefaultIcon of the BaseItem, 0 for a template without it
    /// (ReadFieldINT's default, 0x0075344A); the icon is written even when it comes out empty (0x0075347F).
    #[test]
    fn read_display_0x007532e0_writes_the_templates_icon_or_bitm_bases() {
        let mut out = callers();
        read_display(None, |_| Some("bitm".into()), &mut out);
        assert_eq!(out, callers());

        for (icon, expected) in [("it.sword.tga", "it.sword"), ("it_sword", "it_sword")] {
            let mut out = callers();
            let t = TemplateFields {
                icon: Some(icon.into()),
                ..fields()
            };
            let mut asked = false;
            read_display(
                Some(&t),
                |_| {
                    asked = true;
                    None
                },
                &mut out,
            );
            assert_eq!(out.icon, expected);
            assert!(!asked);
        }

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

        let t = TemplateFields {
            icon: None,
            base_item: None,
            ..fields()
        };
        let mut asked = None;
        let mut out = callers();
        read_display(
            Some(&t),
            |b| {
                asked = Some(b);
                None
            },
            &mut out,
        );
        assert_eq!(asked, Some(0));
        assert_eq!(out.icon, "");
    }

    /// `ItemTemplate::ReadDisplay` 0x007532E0 writes the name (0x0075351B), the description (0x007535BE) and the
    /// ability (0x007535F0) only where the template has LocalizedName, Description and AbilityID, the caller's values
    /// staying otherwise; the flag is the field's presence, not its text: a present LocString whose text comes out
    /// empty (`LocString::GetText` 0x004D1EB0) still replaces the caller's.
    #[test]
    fn read_display_0x007532e0_writes_a_text_or_the_ability_only_where_present() {
        let mut out = callers();
        read_display(Some(&fields()), no_default, &mut out);
        assert_eq!(
            (out.name.as_str(), out.description.as_str(), out.ability),
            ("Longsword", "A blade.", 7)
        );

        let mut out = callers();
        let t = TemplateFields {
            localized_name: None,
            description: None,
            ability_id: None,
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!(
            (out.name.as_str(), out.description.as_str(), out.ability),
            ("old name", "old text", 9)
        );

        let mut out = callers();
        let t = TemplateFields {
            localized_name: Some(String::new()),
            description: Some(String::new()),
            ..fields()
        };
        read_display(Some(&t), no_default, &mut out);
        assert_eq!((out.name.as_str(), out.description.as_str()), ("", ""));
    }

    /// 0x00640330: a known-recipe list with no buffer (begin null), or with a buffer but no element (end equal to
    /// begin), is empty and the screen (0x007276E0) lists nothing; a list holding one recipe is not empty, so the
    /// screen goes on to list it.
    #[test]
    fn listed_goes_by_the_known_recipe_list() {
        let world = World::default();
        assert!(world.party_recipes().is_empty());
        assert!(listed(&rows(), &world).is_empty());

        let mut world = World::default();
        *world.party_recipes_mut() = vec![1];
        world.party_recipes_mut().clear();
        assert!(world.party_recipes_mut().capacity() > 0);
        assert!(listed(&rows(), &world).is_empty());

        *world.party_recipes_mut() = vec![1];
        let listed = listed(&rows(), &world);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 1);
        assert_eq!(listed[0].product, "Poultice.uti");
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
        *world.party_recipes_mut() = known;
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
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
        w.insert_part(i, data);
        w.holdings_mut(party).unwrap().inventory.push(i);
    }

    /// `GUICrafting::OnShow` 0x007276E0: without the party's `Inventory` nothing is built (0x00727738); an empty known
    /// list lists nothing and goes on to the counts (0x00640330, 0x00727B72); one Recipe per known id that is listed,
    /// in the order known (0x00727796-0x00727B6C); a row of Type 0 is left out, one with a Type is listed even with no
    /// ItemCreated, and an id the table lacks reads Type 0 (0x007279C9).
    #[test]
    fn on_show_lists_the_known_recipes_that_have_a_type_in_the_order_known() {
        let mut world = World::default();
        *world.party_recipes_mut() = vec![1];
        let party = world.party();
        world.destroy(party);
        let data = rows();
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        assert_eq!(gui_crafting_on_show(&f, named), None);

        assert_eq!(shown(Vec::new()), Some(Vec::new()));
        let ids = |known| -> Vec<i32> { shown(known).unwrap().iter().map(|r| r.id).collect() };
        assert_eq!(ids(vec![4, 1, 3]), [4, 1, 3]);
        assert_eq!(ids(vec![2, 3, 99]), [3]);
    }

    /// `GUICrafting::OnShow` 0x007276E0: the Recipe's ID is the known id, Type and Skill the row's
    /// (0x00727A21-0x00727A23); a StrRef of 0 names it "?" and the Label, another its text (0x00727865, 0x0072787B),
    /// empty where the talk table has none; ProductResRef is ItemCreated less its last 4 characters, whatever they are
    /// (0x00727A09); the product's display is ReadDisplay's of the ProductResRef made a CResRef, lower case
    /// (0x00727203, 0x00727239).
    #[test]
    fn on_show_gives_a_recipe_its_row_its_name_and_its_products_display() {
        let r = &shown(vec![1, 3]).unwrap();
        assert_eq!((r[0].id, r[0].kind, r[0].skill), (1, 3, 100062));
        assert_eq!((r[1].id, r[1].kind, r[1].skill), (3, 4, 100064));

        let names: Vec<String> = shown(vec![1, 3, 4]).unwrap().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["?Poultice", "Salve", ""]);

        assert_eq!(r[0].product_resref, "Poultice");
        assert_eq!(product_resref("sword.utx"), "sword");
        assert_eq!(product_resref(""), "");

        assert_eq!(r[0].product_name, "N:poultice");
        assert_eq!(r[0].product_icon, "I:poultice");
        assert_eq!(r[0].product_description, "D:poultice");
        assert_eq!(r[0].product_ability, 5);
    }

    /// `GUICrafting::OnShow` 0x007276E0: an Ingredient per count above 0 (0x00727A5D-0x00727AB8), in column order, its
    /// tag as the table has it and its Need the count, the template the tag's CResRef; after the list is built each
    /// ingredient's Have is the backpack's count of its tag, compared exactly (0x00727B99).
    #[test]
    fn on_show_adds_an_ingredient_per_count_above_zero_and_counts_each_in_the_backpack() {
        let r = &shown(vec![1]).unwrap()[0];
        let got: Vec<(&str, i32, &str)> = r
            .ingredients
            .iter()
            .map(|i| (i.tag.as_str(), i.need, i.name.as_str()))
            .collect();
        assert_eq!(got, [("elfroot", 1, "N:elfroot"), ("Flask", 2, "N:flask")]);
        // `GUI::Recipe::AddIngredient` 0x007273C0 hands the tag and count unchanged to the ctor 0x00725E70 and appends
        // (push_back 0x006F1340): each added ingredient is that ctor's, icon included, in the order added.
        let made = |tag: &str, need: i32| {
            IngredientView::ingredient(tag, need, |key| {
                let d = named(key);
                Some((d.name, d.icon))
            })
        };
        assert_eq!(r.ingredients, [made("elfroot", 1), made("Flask", 2)]);
        assert_eq!(
            (r.ingredients[0].name.as_str(), r.ingredients[0].icon.as_str()),
            ("N:elfroot", "I:elfroot")
        );
        assert!(shown(vec![3]).unwrap()[0].ingredients.is_empty());

        let mut world = World::default();
        *world.party_recipes_mut() = vec![1];
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        carry(&mut world, "flask");
        carry(&mut world, "Flask");
        let data = rows();
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        let r = &gui_crafting_on_show(&f, named).unwrap()[0];
        let have: Vec<i32> = r.ingredients.iter().map(|i| i.have).collect();
        assert_eq!(have, [2, 1]);
        assert!(!r.have_all(), "1 Flask of 2");
    }

    /// Recipes of the given (tag, Need) ingredients, every Have 0 as built (0x00725E70).
    fn recipes(of: &[&[(&str, i32)]]) -> Vec<RecipeView> {
        of.iter()
            .map(|ingredients| RecipeView {
                ingredients: ingredients
                    .iter()
                    .map(|(tag, need)| IngredientView::ingredient(tag, *need, |_| None))
                    .collect(),
                ..Default::default()
            })
            .collect()
    }

    fn haves(r: &[RecipeView]) -> Vec<Vec<i32>> {
        r.iter()
            .map(|r| r.ingredients.iter().map(|i| i.have).collect())
            .collect()
    }

    /// `HandleMessage_CountIngredientsMessage` 0x007262D0: every ingredient of every recipe gets the backpack's count
    /// of its tag (0x007615F0), a tag not held 0. HaveAllIngredients is cleared only where a Need is strictly above its
    /// Have: a Have equal to its Need keeps it 1, and a recipe with no ingredients keeps it 1 (set before the empty
    /// inner loop).
    #[test]
    fn count_ingredients_message_counts_every_ingredient_and_clears_have_all_only_below_a_need() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        carry(&mut world, "flask");
        let f = crate::scripting::delivery::functions(&mut world);
        let mut r = recipes(&[&[("elfroot", 1), ("flask", 1)], &[("trigger", 1), ("elfroot", 5)]]);
        handle_message_count_ingredients_message(&f, &mut r);
        assert_eq!(haves(&r), vec![vec![2, 1], vec![0, 2]]);

        let mut r = recipes(&[
            &[("elfroot", 2)],
            &[("elfroot", 3)],
            &[("elfroot", 1), ("flask", 2)],
            &[],
        ]);
        handle_message_count_ingredients_message(&f, &mut r);
        let all: Vec<bool> = r.iter().map(|r| r.have_all()).collect();
        assert_eq!(all, [true, false, false, true]);
    }

    /// Each call counts afresh: after the backpack changes, a second call gives the new counts and HaveAllIngredients
    /// from them (as after the craft, 0x00726518); only Have is written (the ingredient's +0xD4): with every Have put
    /// back, the recipes are as they were before the call, their tags, Needs, order and number.
    #[test]
    fn count_ingredients_message_counts_afresh_on_each_call_and_changes_only_have() {
        let mut world = World::default();
        carry(&mut world, "elfroot");
        let mut r = recipes(&[&[("elfroot", 1)]]);
        handle_message_count_ingredients_message(&crate::scripting::delivery::functions(&mut world), &mut r);
        assert!(r[0].have_all());
        let party = world.party();
        world.holdings_mut(party).unwrap().inventory.clear();
        handle_message_count_ingredients_message(&crate::scripting::delivery::functions(&mut world), &mut r);
        assert_eq!(haves(&r), vec![vec![0]]);
        assert!(!r[0].have_all());
        carry(&mut world, "elfroot");
        carry(&mut world, "elfroot");
        handle_message_count_ingredients_message(&crate::scripting::delivery::functions(&mut world), &mut r);
        assert_eq!(haves(&r), vec![vec![2]]);
        assert!(r[0].have_all());

        let mut r = recipes(&[&[("elfroot", 3), ("flask", 1)], &[], &[("flask", 2)]]);
        r[0].id = 7;
        r[2].name = "Salve".to_owned();
        let before = r.clone();
        handle_message_count_ingredients_message(&crate::scripting::delivery::functions(&mut world), &mut r);
        assert_eq!(haves(&r), vec![vec![2, 0], vec![], vec![0]]);
        for i in r.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
            i.have = 0;
        }
        assert_eq!(r, before);
    }
}
