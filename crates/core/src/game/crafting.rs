//! Crafting (herbalism, poison-making, trap-making): the recipes the party knows, what the crafting screen lists of them,
//! and making one, as the engine's `GUICrafting` and the party's `Inventory` do it. The host's screen (crafting.gfx, the
//! full-screen GUI `Crafting`, scene 0x26) shows what is here and sends the movie's CraftItem to [`craft_item`].
//!
//! Read in the GOG exe (DAOrigins.exe 1.05) for this file:
//!
//! - ShowCraftingGUI(nCraftingSkillID) (`ScriptCommand::SHOWCRAFTINGGUI` 0x00663AB0): a skill of 0 does nothing; any other
//!   sends ShowCraftingGUIMessage(skill), whose handler (`DragonAgeGUISystem::HandleMessage_ShowCraftingGUIMessage`
//!   0x0060B300) sets scene 0x26's `Skill` (+0xC0) and, unless the scene is shown (+0xBC), opens the full-screen GUI
//!   `Crafting` (DAOLib dev/script_commands/inventory.md). The skills' own script is skill_crafting.ncs (abi_base's
//!   SpellScript of TRAP_MAKING, HERBALISM and POISON_MAKING).
//! - The known recipes are the party `Inventory`'s list at +0x38 (saved as 16227, SAVE_WRITER.md). An item of base item
//!   0x6C (108, a recipe) added to an `Inventory` is not placed: `Inventory::Add` (0x00740950, 0x00740A5E) hands its
//!   ItemCraftingRecipeID (+0x670) to 0x007408B0, which appends the id unless the list has it (0x00768B80 the find), and
//!   deletes the item (`loot::add_item`'s `learn_recipe`; the id is the template's CraftingRecipeID).
//! - The screen's list (`GUICrafting`'s show, 0x007276E0): nothing when the list is empty (0x00640330); else for each known
//!   id in order, crafting_recipes (table 144, columns by their hashes: StrRef 0x406341BE, Label 0xB49CA166, Type
//!   0x12A02374, Skill 0xE436D882, Ingredient1-4, Count1-4, ItemCreated 0x781EA8E1) gives a `Recipe` when its Type is
//!   not 0: ID, Type, Skill, Name (the StrRef's text, or for a StrRef of 0 the literal "?" at 0xAEC7B4 put before
//!   the Label, `0x004C35F0`), ProductResRef (ItemCreated less its last 4 characters) and, from that template (0x007532E0), ProductName
//!   (LocalizedName), ProductIcon (its Icon, else bitm_base's), ProductDescription and ProductAbilityID (AbilityID); one
//!   `Ingredient` (0x007273C0, ctor 0x00725E70) per CountN above 0: its tag, Name and Icon from the template of that name,
//!   Need the count. Then `CountIngredientsMessage` (0x007262D0): each ingredient's Have is the backpack's count of it,
//!   and HaveAllIngredients is 1 unless some Have is below its Need.
//! - The count (0x007615F0): over the party's `Backpack` (the `Inventory`'s +8; the plot items are another list), those whose tag
//!   (+0xB8) equals the name (0x004C0DE0) add their stack (+0x5F0) where they stack (0x00753C60), else 1.
//! - CraftItemMessage(recipe, character) (`GUICrafting::HandleMessage_CraftItemMessage` 0x00726430): nothing without the
//!   party's `Inventory`; else the craft (0x0073FE00, below), then EVENT_TYPE_CRAFT_ITEM (102) with object 0 the character,
//!   creator and target the module, delivered at once (`AIMaster::DeliverNow`), then the counts again (0x007262D0). The
//!   handler checks no skill: the movie's Create button is enabled only while HaveAllIngredients holds and the selected
//!   character has the recipe's Skill (Crafting.as, SelectedCharMeetsRequirements).
//! - The craft (0x0073FE00, on the party's `Inventory`): nothing for a recipe not known (0x0073FD60); nothing if any
//!   ingredient with a count above 0 is short (the count above); the product is made from ItemCreated (a new item,
//!   vtable +0x1C4 the template load), nothing if it cannot be; then for each ingredient the first backpack item of its
//!   tag (0x007613A0) is taken, again and again until the count is met: one that stacks loses min(left, its stack), one
//!   that does not goes whole and counts 1 (the backpack's remove, slot +8); then the product is added to the backpack
//!   (0x00761940).
//!
//! The product's add to the backpack (0x00761940, the add with the global flag 8 set) is `add_item` here: it merges onto a
//! stack and raises INVENTORY_ADDED as a take does.

use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::game::Data;

/// crafting_recipes (m2da_base's id, the movie's `_2DA.TABLE_CRAFTING_RECIPES`).
pub const TABLE_RECIPES: i32 = 144;
/// script.ldf's EVENT_TYPE_CRAFT_ITEM.
pub const EVENT_CRAFT_ITEM: i32 = 102;
/// bitm_base's row of a crafting recipe item.
pub const BASE_ITEM_RECIPE: i32 = 108;

/// A row of crafting_recipes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeRow {
    pub id: i32,
    pub label: String,
    pub strref: i32,
    /// Its group on the screen, a row of crafting_recipe_types.
    pub kind: i32,
    /// The ability its maker needs: a rank of a crafting skill.
    pub skill: i32,
    /// Its ingredients with a count above 0, in column order: (tag, count).
    pub ingredients: Vec<(String, i32)>,
    /// ItemCreated: the product's template (".uti" kept as the table has it).
    pub product: String,
}

/// Row `id` of crafting_recipes; none where the table has no such row.
pub fn recipe_row(data: &dyn Data, id: i32) -> Option<RecipeRow> {
    let int = |column: &str| data.m2da_int(TABLE_RECIPES, column, id, "");
    let text = |column: &str| data.m2da_string(TABLE_RECIPES, column, id, "").unwrap_or_default();
    let skill = int("Skill")?;
    let ingredients = (1..=4)
        .map(|n| (text(&format!("Ingredient{n}")), int(&format!("Count{n}")).unwrap_or(0)))
        .filter(|(_, count)| *count > 0)
        .collect();
    Some(RecipeRow {
        id,
        label: text("Label"),
        strref: int("StrRef").unwrap_or(0),
        kind: int("Type").unwrap_or(0),
        skill,
        ingredients,
        product: text("ItemCreated"),
    })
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
    mut display: impl FnMut(&str) -> crate::gui::panels::crafting::ItemDisplay,
) -> Option<Vec<crate::gui::panels::crafting::RecipeView>> {
    use crate::gui::panels::crafting::{ItemDisplay, RecipeView};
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
/// backpack's count of its tag ([`Functions::backpack_count`]); HaveAllIngredients follows from the counts
/// ([`RecipeView::have_all`](crate::interface::panels::crafting::RecipeView::have_all): the exe sets it 1 per recipe and
/// clears it at an ingredient whose Need is above its Have).
///
/// Not ported: the early return where the party `Inventory`'s backpack (its +8) is null (0x007262F5). Both callers have
/// already returned without the `Inventory` (0x00727738 in OnShow, 0x0072646A in CraftItemMessage), and an `Inventory`
/// always holds its backpack: the craft reads it unchecked (0x0073FF6C). The return value is read by neither caller
/// (0x00727B9E, 0x0072651D).
pub fn handle_message_count_ingredients_message(
    f: &Functions<'_>,
    recipes: &mut [crate::gui::panels::crafting::RecipeView],
) {
    for i in recipes.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
        i.have = f.backpack_count(&i.tag);
    }
}

/// The party's `Backpack`, in order: the craft counts and takes from the inventory's +8 (0x0073FF6C), whose
/// `Backpack::CountByTag` (0x007615F0) and `FindByTag` (0x007613A0) walk that list alone. The plot items are another list of
/// the inventory (+0x18, `Inventory::Add` 0x00740950 routes a plot item there), so a plot item is never an ingredient.
fn backpack(world: &World) -> Vec<u32> {
    use crate::game::items::inventory::InventoryList;
    world
        .backpack(world.party())
        .iter()
        .copied()
        .filter(|&i| {
            world
                .get(i)
                .and_then(|o| o.item.as_ref())
                .is_some_and(|d| InventoryList::of(d) == InventoryList::Backpack)
        })
        .collect()
}

impl Functions<'_> {
    /// How many of a tag the party's backpack holds (0x007615F0; the tag compared exactly, as 0x007613A0's find does): a stack's size where it stacks, else 1 each.
    pub fn backpack_count(&self, tag: &str) -> i32 {
        backpack(self.world)
            .into_iter()
            // The tag compared exactly, no case folding (0x00761657, `Backpack::CountByTag`).
            .filter(|&i| self.world.get(i).is_some_and(|o| o.tag == tag))
            .map(|i| {
                if self.stacks(i) {
                    self.item(i).map_or(0, |d| d.stack)
                } else {
                    1
                }
            })
            .sum()
    }

    /// The craft (0x0073FE00): the ingredients out of the party's backpack and the product into it. False where nothing
    /// was made: a recipe not known or not in the table, an ingredient short, a product that cannot be made.
    fn craft(&mut self, id: i32) -> bool {
        if !self.world.recipes.contains(&id) {
            return false;
        }
        let Some(row) = self.data.and_then(|d| recipe_row(d, id)) else {
            return false;
        };
        if row
            .ingredients
            .iter()
            .any(|(tag, need)| self.backpack_count(tag) < *need)
        {
            return false;
        }
        let Some(product) = self.make_item(&row.product) else {
            return false;
        };
        for (tag, need) in &row.ingredients {
            let mut left = *need;
            while left > 0 {
                let Some(item) = backpack(self.world)
                    .into_iter()
                    // `FindByTag`'s compare is the same exact string `==` (0x00761408).
                    .find(|&i| self.world.get(i).is_some_and(|o| o.tag == *tag))
                else {
                    break;
                };
                if self.stacks(item) {
                    let n = left.min(self.item(item).map_or(0, |d| d.stack));
                    left -= n;
                    self.remove_item(item, n);
                } else {
                    left -= 1;
                    self.remove_item(item, -1);
                }
            }
        }
        let party = self.world.party();
        self.add_item(product, party);
        true
    }
}

/// The screen's CraftItem (`GUICrafting.CraftItem <recipe> <character>`, 0x00726430): the craft, then
/// EVENT_TYPE_CRAFT_ITEM to the module with the character as object 0. Whether an item was made (the event is raised
/// either way, as the handler raises it).
pub fn craft_item(f: &mut Functions<'_>, recipe: i32, character: u32) -> bool {
    if f.world.get(f.world.party()).is_none() {
        return false;
    }
    let made = f.craft(recipe);
    let module = f.world.module();
    let mut e = EventData::new(EVENT_CRAFT_ITEM);
    e.creator = module;
    e.target = module;
    e.objects = vec![character];
    if let Err(error) = f.run_on_object(module, e) {
        f.log.push(format!("CRAFT_ITEM {recipe}: {error}"));
    }
    made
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
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Recipe 1 (herbalism 1): 1 elfroot and 2 flasks make a poultice; recipe 2 has no product. Elfroot and flasks stack
    /// (base 30, StackSize 99); a trap trigger (base 31) does not.
    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table == 6 {
                return column
                    .eq_ignore_ascii_case("StackSize")
                    .then_some(if row == 30 { 99 } else { 1 });
            }
            if table != TABLE_RECIPES || !(1..=2).contains(&row) {
                return None;
            }
            Some(match column {
                "Skill" => 100061,
                "Type" => 3,
                "Count1" => 1,
                "Count2" => 2,
                "Count3" => i32::from(row == 1),
                _ => 0,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            if table != TABLE_RECIPES || !(1..=2).contains(&row) {
                return None;
            }
            Some(
                match (column, row) {
                    ("Label", _) => "Poultice",
                    ("Ingredient1", _) => "elfroot",
                    ("Ingredient2", _) => "flask",
                    ("Ingredient3", _) => "trigger",
                    ("ItemCreated", 1) => "poultice.uti",
                    _ => "",
                }
                .into(),
            )
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            let base = match resref {
                "elfroot" | "flask" | "poultice" => 30,
                "trigger" => 31,
                _ => return None,
            };
            Some(ItemTemplate {
                base_item: base,
                stack: 1,
                tag: resref.into(),
                ability: -1,
                ..Default::default()
            })
        }
    }

    fn give(f: &mut Functions<'_>, resref: &str, stack: i32) -> u32 {
        let item = f.make_item(resref).unwrap();
        f.item_mut(item).unwrap().stack = stack;
        let party = f.world.party();
        f.put_in(party, item);
        item
    }

    #[test]
    fn a_recipe_takes_its_ingredients_and_gives_its_product() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        world.recipes = vec![1, 2];
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        give(&mut f, "elfroot", 3);
        give(&mut f, "flask", 1);
        give(&mut f, "flask", 1);
        give(&mut f, "trigger", 1);
        let listed = listed(&Tables, f.world);
        assert_eq!(listed.len(), 2, "recipe 2 has no product but a Type");
        assert_eq!(recipe_name(&Tables, &listed[0]), "?Poultice");
        // 0x007615F0 compares the tag exactly: another case counts none.
        assert_eq!(f.backpack_count("FLASK"), 0);
        assert_eq!(f.backpack_count("flask"), 2);
        assert!(craft_item(&mut f, 1, hero));
        assert!(!craft_item(&mut f, 1, hero), "the flasks and the trigger are used up");
        assert!(!craft_item(&mut f, 7, hero), "not known");
        assert_eq!(f.backpack_count("elfroot"), 2);
        assert_eq!(f.backpack_count("flask"), 0);
        assert_eq!(f.backpack_count("trigger"), 0);
        assert_eq!(f.backpack_count("poultice"), 1);
    }

    /// 0x00640330: a known-recipe list with no buffer (begin null) is empty; the screen (0x007276E0) lists nothing.
    #[test]
    fn a_list_never_given_a_buffer_lists_nothing() {
        let world = World::default();
        assert!(world.recipes.is_empty());
        assert!(listed(&Tables, &world).is_empty());
    }

    /// 0x00640330: a list with a buffer but no element (end equal to begin) is empty too; the screen lists nothing.
    #[test]
    fn a_list_emptied_of_its_recipes_lists_nothing() {
        let mut world = World::default();
        world.recipes = vec![1];
        world.recipes.clear();
        assert!(world.recipes.capacity() > 0);
        assert!(listed(&Tables, &world).is_empty());
    }

    /// 0x00640330: a list holding one recipe is not empty, so the screen goes on to list it.
    #[test]
    fn a_list_of_one_known_recipe_lists_it() {
        let mut world = World::default();
        world.recipes = vec![1];
        let listed = listed(&Tables, &world);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 1);
        assert_eq!(listed[0].product, "poultice.uti");
    }

    /// A world with a hero, the given known recipes, and in the backpack all recipe 1 needs (1 elfroot, 2 flasks, a trigger).
    fn stocked(recipes: Vec<i32>) -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        world.recipes = recipes;
        (world, hero)
    }

    fn stock(f: &mut Functions<'_>) {
        give(f, "elfroot", 1);
        give(f, "flask", 2);
        give(f, "trigger", 1);
    }

    /// 0x0073FD60 searches the whole list: a recipe known after others (here last) is found, and the craft goes on.
    #[test]
    fn a_recipe_known_anywhere_in_the_list_is_crafted() {
        let (mut world, hero) = stocked(vec![5, 9, 1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("poultice"), 1);
        assert_eq!(f.backpack_count("elfroot"), 0);
    }

    /// 0x0073FD60 finds no equal element: a recipe in the table but not known makes nothing and takes nothing (0x0073FE00).
    #[test]
    fn a_recipe_not_in_the_known_list_makes_nothing() {
        let (mut world, hero) = stocked(vec![2, 5]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert!(!craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("poultice"), 0);
        assert_eq!(f.backpack_count("elfroot"), 1);
        assert_eq!(f.backpack_count("flask"), 2);
        assert_eq!(f.backpack_count("trigger"), 1);
    }

    /// 0x0060B300: the skill is set on the scene (0x0060B34D) before the shown test (0x0060B34F), so a shown screen's
    /// Skill becomes the new one.
    #[test]
    fn show_crafting_gui_message_0x0060b300_sets_a_shown_screens_skill() {
        let mut request = Some(7);
        let mut scene_skill = 3;
        handle_message_show_crafting_gui_message(&mut request, Some(&mut scene_skill));
        assert_eq!(scene_skill, 7);
        assert_eq!(request, None, "the request is taken");
    }

    /// 0x0060B300: a scene not shown (+0xBC clear) opens the full-screen GUI `Crafting` (0x0060B358-0x0060B384) with the
    /// skill as its Skill.
    #[test]
    fn show_crafting_gui_message_0x0060b300_opens_the_screen_when_not_shown() {
        let mut request = Some(7);
        assert_eq!(handle_message_show_crafting_gui_message(&mut request, None), Some(7));
        assert_eq!(request, None);
    }

    /// 0x0060B300: a shown scene (`JNZ` at 0x0060B356) is not opened again: the answer is no open.
    #[test]
    fn show_crafting_gui_message_0x0060b300_does_not_reopen_a_shown_screen() {
        let mut request = Some(7);
        let mut scene_skill = 3;
        assert_eq!(
            handle_message_show_crafting_gui_message(&mut request, Some(&mut scene_skill)),
            None
        );
    }

    /// Without a request (no ShowCraftingGUI sent) nothing is opened and a shown Skill stays as it is.
    #[test]
    fn show_crafting_gui_message_0x0060b300_without_a_request_does_nothing() {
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
        const R: i32 = TABLE_RECIPES;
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
    fn named(key: &str) -> crate::gui::panels::crafting::ItemDisplay {
        crate::gui::panels::crafting::ItemDisplay {
            name: format!("N:{key}"),
            icon: format!("I:{key}"),
            description: format!("D:{key}"),
            ability: 5,
        }
    }

    /// OnShow's recipes over `rows()` with `known` the known list.
    fn shown(known: Vec<i32>) -> Option<Vec<crate::gui::panels::crafting::RecipeView>> {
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
    fn on_show_0x007276e0_without_the_party_builds_nothing() {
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
    fn on_show_0x007276e0_with_no_known_recipe_lists_nothing() {
        assert_eq!(shown(Vec::new()), Some(Vec::new()));
    }

    /// 0x00727796-0x00727B6C: one Recipe per known id that is listed, in the order known.
    #[test]
    fn on_show_0x007276e0_lists_in_the_order_known() {
        let ids: Vec<i32> = shown(vec![4, 1, 3]).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [4, 1, 3]);
    }

    /// 0x007279C9: a row of Type 0 is left out; one with a Type is listed even with no ItemCreated; an id the table lacks
    /// reads Type 0.
    #[test]
    fn on_show_0x007276e0_lists_a_row_by_its_type_not_its_product() {
        let ids: Vec<i32> = shown(vec![2, 3, 99]).unwrap().iter().map(|r| r.id).collect();
        assert_eq!(ids, [3]);
    }

    /// 0x00727A21-0x00727A23: the Recipe's ID is the known id, Type and Skill the row's.
    #[test]
    fn on_show_0x007276e0_gives_the_id_type_and_skill() {
        let r = &shown(vec![1, 3]).unwrap();
        assert_eq!((r[0].id, r[0].kind, r[0].skill), (1, 3, 100062));
        assert_eq!((r[1].id, r[1].kind, r[1].skill), (3, 4, 100064));
    }

    /// 0x00727865: a StrRef of 0 is "?" and the Label; another is its text (0x0072787B), empty where the talk table has none.
    #[test]
    fn on_show_0x007276e0_names_a_recipe_by_its_strref_or_label() {
        let names: Vec<String> = shown(vec![1, 3, 4]).unwrap().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["?Poultice", "Salve", ""]);
    }

    /// 0x00727A09: ProductResRef is ItemCreated less its last 4 characters, whatever they are.
    #[test]
    fn on_show_0x007276e0_cuts_the_last_four_characters_of_item_created() {
        assert_eq!(shown(vec![1]).unwrap()[0].product_resref, "Poultice");
        assert_eq!(product_resref("sword.utx"), "sword");
        assert_eq!(product_resref(""), "");
    }

    /// 0x00727203, 0x00727239: the product's display is ReadDisplay's of the ProductResRef made a CResRef (lower case).
    #[test]
    fn on_show_0x007276e0_reads_the_products_template_by_its_resref() {
        let r = &shown(vec![1]).unwrap()[0];
        assert_eq!(r.product_name, "N:poultice");
        assert_eq!(r.product_icon, "I:poultice");
        assert_eq!(r.product_description, "D:poultice");
        assert_eq!(r.product_ability, 5);
    }

    /// 0x00727A5D-0x00727AB8: an Ingredient per count above 0, in column order, its tag as the table has it and its Need
    /// the count; the template is the tag's CResRef.
    #[test]
    fn on_show_0x007276e0_adds_an_ingredient_per_count_above_zero() {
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
    fn on_show_0x007276e0_counts_each_ingredient_in_the_backpack() {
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
    fn recipes(of: &[&[(&str, i32)]]) -> Vec<crate::gui::panels::crafting::RecipeView> {
        of.iter()
            .map(|ingredients| {
                let mut r = crate::gui::panels::crafting::RecipeView::default();
                for (tag, need) in *ingredients {
                    r.add_ingredient(tag, *need, |_| None);
                }
                r
            })
            .collect()
    }

    fn haves(r: &[crate::gui::panels::crafting::RecipeView]) -> Vec<Vec<i32>> {
        r.iter()
            .map(|r| r.ingredients.iter().map(|i| i.have).collect())
            .collect()
    }

    /// Every ingredient of every recipe gets the backpack's count of its tag (0x007615F0), a tag not held 0.
    #[test]
    fn count_ingredients_message_0x007262d0_counts_every_ingredient_of_every_recipe() {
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
    fn count_ingredients_message_0x007262d0_have_all_unless_a_need_is_above_its_have() {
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
    fn count_ingredients_message_0x007262d0_a_recipe_without_ingredients_has_all() {
        let mut world = World::default();
        let f = Functions::new(&mut world);
        let mut r = recipes(&[&[]]);
        handle_message_count_ingredients_message(&f, &mut r);
        assert!(r[0].have_all());
    }

    /// Each call counts afresh: after the backpack changes, a second call gives the new counts and HaveAllIngredients from
    /// them (as after the craft, 0x00726518).
    #[test]
    fn count_ingredients_message_0x007262d0_counts_afresh_on_each_call() {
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
    fn count_ingredients_message_0x007262d0_changes_only_have() {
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

    /// `Tables` with recipe 1's Count3 (its trigger) 0.
    struct NoTrigger;

    impl Data for NoTrigger {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            if table == TABLE_RECIPES && column == "Count3" {
                return Some(0);
            }
            Tables.m2da_int(table, column, row, file)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            Tables.m2da_float(table, column, row, file)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            Tables.m2da_string(table, column, row, file)
        }
        fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
            Tables.item_template(resref)
        }
    }

    /// 0x0073FF81-0x0073FFA9: one ingredient short (no trigger) and nothing is made, nothing taken, even of those that were
    /// there.
    #[test]
    fn craft_recipe_0x0073fe00_with_an_ingredient_short_takes_nothing() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        give(&mut f, "elfroot", 1);
        give(&mut f, "flask", 2);
        assert!(!craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("elfroot"), 1);
        assert_eq!(f.backpack_count("flask"), 2);
        assert_eq!(f.backpack_count("poultice"), 0);
    }

    /// JLE at 0x0073FF86 and 0x0074008D: an ingredient of count 0 is neither asked for nor taken.
    #[test]
    fn craft_recipe_0x0073fe00_neither_checks_nor_takes_a_count_of_zero() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&NoTrigger);
        give(&mut f, "elfroot", 1);
        give(&mut f, "flask", 2);
        assert!(craft_item(&mut f, 1, hero), "no trigger needed");
        give(&mut f, "elfroot", 1);
        give(&mut f, "flask", 2);
        give(&mut f, "trigger", 1);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("trigger"), 1, "the trigger is not taken");
    }

    /// 0x0074002F: a product whose template does not load (recipe 2, no ItemCreated) makes nothing and takes nothing.
    #[test]
    fn craft_recipe_0x0073fe00_with_no_product_template_takes_nothing() {
        let (mut world, hero) = stocked(vec![2]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert!(!craft_item(&mut f, 2, hero));
        assert_eq!(f.backpack_count("elfroot"), 1);
        assert_eq!(f.backpack_count("flask"), 2);
    }

    /// 0x007400BF-0x007400D9: a stack bigger than the count loses only the count and keeps the rest.
    #[test]
    fn craft_recipe_0x0073fe00_takes_only_the_count_from_a_bigger_stack() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        give(&mut f, "elfroot", 5);
        give(&mut f, "flask", 3);
        give(&mut f, "trigger", 1);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("elfroot"), 4);
        assert_eq!(f.backpack_count("flask"), 1);
    }

    /// 0x007400EA-0x007400F7: an item that does not stack goes whole and counts 1: of two triggers one is left.
    #[test]
    fn craft_recipe_0x0073fe00_takes_a_non_stacking_item_whole_as_one() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        give(&mut f, "trigger", 1);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("trigger"), 1);
    }

    /// 0x00740093-0x00740128: the first item of the tag is taken, then the next, until the count is met: a stack of 1
    /// then one of 5 for 2 flasks leaves the 5 at 4.
    #[test]
    fn craft_recipe_0x0073fe00_takes_from_the_first_items_until_the_count_is_met() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        give(&mut f, "elfroot", 1);
        let first = give(&mut f, "flask", 1);
        let second = give(&mut f, "flask", 5);
        give(&mut f, "trigger", 1);
        assert!(craft_item(&mut f, 1, hero));
        let party = f.world.party();
        assert!(
            !f.world.get(party).unwrap().inventory.contains(&first),
            "the first stack is taken whole"
        );
        assert_eq!(f.item(second).map(|d| d.stack), Some(4));
    }

    /// 0x0074014F, 0x0074018F: the product is added to the party's backpack and the craft answers that it made one.
    #[test]
    fn craft_recipe_0x0073fe00_adds_the_product_to_the_backpack() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert_eq!(f.backpack_count("poultice"), 0);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("poultice"), 1);
    }

    /// The module's script in the CraftItem tests.
    const MODULE_SCRIPT: &str = "module_core";

    struct ModuleScripts(std::sync::Arc<crate::scripting::machine::Script>);

    impl crate::scripting::events::Scripts for ModuleScripts {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            (name == MODULE_SCRIPT).then(|| self.0.clone())
        }
    }

    /// The module's script: prints its event's type, creator, target and object 0, one line each.
    fn module_script() -> ModuleScripts {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, INT_TO_STRING,
            OBJECT_TO_STRING, PRINT_STRING,
        };
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        let int = |i| Op::Const(Value::Int(i));
        let action = |command, args| Op::Action { command, args };
        let mut ops = vec![
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
        ];
        for getter in [GET_EVENT_CREATOR, GET_EVENT_TARGET] {
            ops.extend([
                int(0),
                action(GET_CURRENT_EVENT, 0),
                action(getter, 1),
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ]);
        }
        ops.extend([
            int(0),
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_OBJECT, 2),
            action(OBJECT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ]);
        ModuleScripts(std::sync::Arc::new(Script::assemble(MODULE_SCRIPT, ops)))
    }

    /// What the module's script printed: (type, creator, target, object 0) for each event it heard.
    fn heard(log: &[String]) -> Vec<[String; 4]> {
        log.chunks(4)
            .filter(|c| c.len() == 4)
            .map(|c| [c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone()])
            .collect()
    }

    /// The event 0x00726430 delivers: EVENT_TYPE_CRAFT_ITEM, from the module to the module, object 0 the character.
    fn craft_event(module: u32, character: u32) -> [String; 4] {
        let id = |o: u32| (o as i32).to_string();
        [EVENT_CRAFT_ITEM.to_string(), id(module), id(module), id(character)]
    }

    /// 0x0072646A: with no party `Inventory` (party +0x20C null) nothing is crafted, no event is raised, and the answer is false.
    #[test]
    fn craft_item_message_0x00726430_without_the_party_does_nothing() {
        let (mut world, hero) = stocked(vec![1]);
        let module = world.module();
        world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
        let party = world.party();
        world.destroy(party);
        let mut scripts = module_script();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        f.scripts = Some(&mut scripts);
        assert!(!craft_item(&mut f, 1, hero));
        assert!(heard(&f.log).is_empty(), "{:?}", f.log);
        assert_eq!(f.backpack_count("poultice"), 0);
    }

    /// 0x00726478: the recipe (message +4) is crafted on the party's `Inventory` (0x0073FE00): the ingredients are taken
    /// from the backpack and the product put in it.
    #[test]
    fn craft_item_message_0x00726430_crafts_the_recipe() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("poultice"), 1);
        assert_eq!(f.backpack_count("elfroot"), 0);
        assert_eq!(f.backpack_count("flask"), 0);
        assert_eq!(f.backpack_count("trigger"), 0);
    }

    /// 0x0072649C, 0x007264E2, 0x007264F3: EVENT_TYPE_CRAFT_ITEM (0x66) is delivered at once to the module, the module its
    /// creator and target, and object 0 is the message's character (+8, `SetObject(0, …)` at 0x007264B3).
    #[test]
    fn craft_item_message_0x00726430_delivers_craft_item_to_the_module() {
        assert_eq!(EVENT_CRAFT_ITEM, 0x66);
        let (mut world, hero) = stocked(vec![1]);
        let module = world.module();
        world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
        let mut scripts = module_script();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        f.scripts = Some(&mut scripts);
        assert!(craft_item(&mut f, 1, hero));
        assert_eq!(heard(&f.log), vec![craft_event(module, hero)], "{:?}", f.log);
    }

    /// 0x007264A3: object 0 is the character the message names, whoever it is (not the hero).
    #[test]
    fn craft_item_message_0x00726430_gives_the_messages_character_as_object_0() {
        let (mut world, hero) = stocked(vec![1]);
        let area = world.get(hero).unwrap().area;
        let other = world.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        let module = world.module();
        world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
        let mut scripts = module_script();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        f.scripts = Some(&mut scripts);
        craft_item(&mut f, 1, other);
        assert_eq!(heard(&f.log), vec![craft_event(module, other)], "{:?}", f.log);
    }

    /// 0x00726478 to 0x0072647D: CraftRecipe's answer is never read, so the event is raised where nothing is made (a recipe
    /// not known, an ingredient short).
    #[test]
    fn craft_item_message_0x00726430_raises_the_event_when_nothing_is_made() {
        let (mut world, hero) = stocked(vec![1]);
        let module = world.module();
        world.get_mut(module).unwrap().script = MODULE_SCRIPT.into();
        let mut scripts = module_script();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        f.scripts = Some(&mut scripts);
        assert!(!craft_item(&mut f, 1, hero), "no ingredients");
        assert!(!craft_item(&mut f, 7, hero), "not known");
        assert_eq!(
            heard(&f.log),
            vec![craft_event(module, hero), craft_event(module, hero)],
            "{:?}",
            f.log
        );
        assert_eq!(f.backpack_count("poultice"), 0);
    }

    /// 0x00726518: the ingredients are counted again after the craft (CountIngredientsMessage 0x007262D0), so each Have read
    /// once the handler returns is the backpack's after the craft.
    #[test]
    fn craft_item_message_0x00726430_counts_after_the_craft() {
        let (mut world, hero) = stocked(vec![1]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        give(&mut f, "flask", 3);
        let row = listed(&Tables, f.world).remove(0);
        craft_item(&mut f, 1, hero);
        let have: Vec<i32> = row.ingredients.iter().map(|(tag, _)| f.backpack_count(tag)).collect();
        assert_eq!(have, vec![0, 3, 0]);
    }

    /// 0x0073FD60 over an empty list (begin == end) is false: with no known recipe nothing is made.
    #[test]
    fn with_no_known_recipe_nothing_is_made() {
        let (mut world, hero) = stocked(Vec::new());
        let mut f = Functions::new(&mut world);
        f.data = Some(&Tables);
        stock(&mut f);
        assert!(!craft_item(&mut f, 1, hero));
        assert_eq!(f.backpack_count("poultice"), 0);
        assert_eq!(f.backpack_count("flask"), 2);
    }
}

/// The party backpack's count of an ingredient (`Backpack::CountByTag` 0x007615F0, which `Inventory::CraftRecipe` 0x0073FE00 counts
/// and takes by).
#[cfg(test)]
mod craft_ingredients_tests {
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// The craft counts the `Inventory`'s +8, the `Backpack` (LEA ECX, [EDI + 0x8] at 0x0073FF6C): a plot item, kept in the plot
    /// items' list, is no ingredient; and the tag is compared exactly (a tag that differs only in case does not count).
    #[test]
    fn crafting_counts_the_backpack_alone_and_compares_tags_exactly() {
        let (mut w, _) = world();
        let party = w.party();
        for (tag, plot) in [("elfroot", true), ("elfroot", false), ("Elfroot", false)] {
            let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate {
                base_item: 1,
                stack: 1,
                ..Default::default()
            });
            data.plot = plot;
            data.owner = party;
            w.get_mut(i).unwrap().item = Some(data);
            w.get_mut(party).unwrap().inventory.push(i);
        }
        assert_eq!(Functions::new(&mut w).backpack_count("elfroot"), 1);
    }
}
