use super::*;
use crate::game::items::ItemTemplate;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// A template lookup that knows one resref.
fn display(known: &str) -> impl FnOnce(&str) -> ItemDisplay + '_ {
    move |resref| {
        if resref == known {
            ItemDisplay {
                name: "Elfroot".into(),
                icon: "it_elfroot".into(),
                ..Default::default()
            }
        } else {
            ItemDisplay::default()
        }
    }
}

/// `GUI::Ingredient::Ingredient` 0x00725E70 copies the tag as given (+0x58), the CResRef being only the lookup's,
/// which is the tag lower-cased and cut to the first RESREF_LEN characters (0x00A2A220); Need is the count passed
/// in (+0xC4); Have starts at 0 (+0xD4), only `CountIngredientsMessage` (0x007262D0) counts it; Name and Icon are
/// the template's, from `ReadDisplay` (0x007532E0), and empty where no template loads.
#[test]
fn ingredient_0x00725e70_copies_the_tag_and_count_and_reads_the_template_by_its_resref() {
    let i = IngredientView::ingredient("GEN_IM_ElfRoot".into(), 3, display("gen_im_elfroot"));
    assert_eq!((i.tag.as_str(), i.need, i.have), ("GEN_IM_ElfRoot", 3, 0));
    assert_eq!((i.name.as_str(), i.icon.as_str()), ("Elfroot", "it_elfroot"));

    let long = "A".repeat(crate::world::pool::RESREF_LEN + 5);
    let cut = "a".repeat(crate::world::pool::RESREF_LEN);
    let i = IngredientView::ingredient(long, 1, display(&cut));
    assert_eq!(i.name, "Elfroot");
    assert_eq!(i.tag, "A".repeat(RESREF_LEN + 5));

    let i = IngredientView::ingredient("flask".into(), 1, display("elfroot"));
    assert_eq!((i.name.as_str(), i.icon.as_str()), ("", ""));
    assert_eq!(i.need, 1);
}

/// 0x00640330: a known-recipe list with no buffer (begin null), or with a buffer but no element (end equal to
/// begin), is empty and the screen (0x007276E0) lists nothing; a list holding one recipe is not empty, so the
/// screen goes on to list it.
#[test]
fn listed_goes_by_the_known_recipe_list() {
    let world = World::default();
    assert!(listed(&rows(), &world).is_empty());

    let mut world = World::default();
    *world.party_recipes_mut() = vec![1];
    world.party_recipes_mut().clear();
    assert!(listed(&rows(), &world).is_empty());

    *world.party_recipes_mut() = vec![1];
    let listed = listed(&rows(), &world);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, 1);
    assert_eq!(listed[0].product, "Poultice.uti");
}

/// crafting_recipes for the OnShow tests. Row 1: Type 3, Skill 100062, StrRef 0, Label "Poultice", ingredients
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
    f.game.tables = &data;
    gui_crafting_on_show(f.game.world, f.game.tables, named)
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
    f.game.tables = &data;
    assert_eq!(gui_crafting_on_show(f.game.world, f.game.tables, named), None);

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
    assert_eq!(product_resref("sword.utx".into()), "sword");
    assert_eq!(product_resref("élan.uti".into()), "élan");
    assert_eq!(product_resref(String::new()), "");

    assert_eq!(r[0].product_name, "N:poultice");
    assert_eq!(r[0].product_icon, "I:poultice");
    assert_eq!(r[0].product_description, "D:poultice");
    assert_eq!(r[0].product_ability, 5);
}

/// GUICrafting::OnShow (0x007276E0) takes product.Left(product.size() - 4).
/// ECString::Left (0x004C30F0) counts Windows wchar_t units, so the last four are 刀, the surrogate pair and ✨.
#[test]
fn product_resref_removes_four_utf16_units() {
    assert_eq!(product_resref("bladeé刀🗡✨".into()), "bladeé");
}

/// `GUICrafting::OnShow` 0x007276E0: an Ingredient per count above 0 (0x00727A5D-0x00727AB8), in column order, its
/// tag as the table has it and its Need the count, the template the tag's CResRef; after the list is built each
/// ingredient's Have is the backpack's count of its tag, compared exactly (0x00727B99).
#[test]
fn on_show_adds_an_ingredient_per_count_above_zero_and_counts_each_in_the_backpack() {
    let r = &shown(vec![1]).unwrap()[0];
    // AddIngredient (0x007273C0) preserves the tag and uses its lower-case resref for display.
    let got: Vec<_> = r
        .ingredients
        .iter()
        .map(|i| (i.tag.as_str(), i.need, i.have, i.name.as_str(), i.icon.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("elfroot", 1, 0, "N:elfroot", "I:elfroot"),
            ("Flask", 2, 0, "N:flask", "I:flask"),
        ]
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
    f.game.tables = &data;
    let r = &gui_crafting_on_show(f.game.world, f.game.tables, named).unwrap()[0];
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
                .map(|(tag, need)| IngredientView::ingredient((*tag).into(), *need, |_| ItemDisplay::default()))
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
    let mut r = recipes(&[&[("elfroot", 1), ("flask", 1)], &[("trigger", 1), ("elfroot", 5)]]);
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    assert_eq!(haves(&r), vec![vec![2, 1], vec![0, 2]]);

    let mut r = recipes(&[
        &[("elfroot", 2)],
        &[("elfroot", 3)],
        &[("elfroot", 1), ("flask", 2)],
        &[],
    ]);
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    let all: Vec<bool> = r.iter().map(RecipeView::have_all).collect();
    assert_eq!(all, [true, false, false, true]);

    // The same ingredient appears in three recipes. A plot copy cannot add to its available stack.
    let [first, second, _] = *world.backpack(world.party()) else {
        unreachable!()
    };
    world.item_mut(first).unwrap().stack = 4;
    world.item_mut(second).unwrap().plot = true;
    let tables = crate::test_support::TableRows::default().int(crate::tables::bitm_base::ID, "StackSize", 1, 99);
    handle_message_count_ingredients_message(&world, &tables, &mut r);
    assert_eq!(haves(&r), vec![vec![4], vec![4], vec![4, 1], vec![]]);
}

/// Each call counts afresh: after the backpack changes, a second call gives the new counts and HaveAllIngredients
/// from them (as after the craft, 0x00726518); only Have is written (the ingredient's +0xD4): with every Have put
/// back, the recipes are as they were before the call, their tags, Needs, order and number.
#[test]
fn count_ingredients_message_counts_afresh_on_each_call_and_changes_only_have() {
    let mut world = World::default();
    carry(&mut world, "elfroot");
    let mut r = recipes(&[&[("elfroot", 1)]]);
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    assert!(r[0].have_all());
    let party = world.party();
    world.holdings_mut(party).unwrap().inventory.clear();
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    assert_eq!(haves(&r), vec![vec![0]]);
    assert!(!r[0].have_all());
    carry(&mut world, "elfroot");
    carry(&mut world, "elfroot");
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    assert_eq!(haves(&r), vec![vec![2]]);
    assert!(r[0].have_all());

    let mut r = recipes(&[&[("elfroot", 3), ("flask", 1)], &[], &[("flask", 2)]]);
    r[0].id = 7;
    r[2].name = "Salve".to_owned();
    let before = r.clone();
    handle_message_count_ingredients_message(&world, &crate::game::NO_TABLES, &mut r);
    assert_eq!(haves(&r), vec![vec![2, 0], vec![], vec![0]]);
    for i in r.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
        i.have = 0;
    }
    assert_eq!(r, before);
}
