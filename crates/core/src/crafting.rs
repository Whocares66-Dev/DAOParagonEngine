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
//!   0x12A02374, Skill 0xE436D882, Ingredient1-4, Count1-4, ItemCreated 0x781EA8E1) gives a `Recipe` when ItemCreated
//!   is not empty: ID, Type, Skill, Name (the StrRef's text, or for a StrRef of 0 the literal "?" at 0xAEC7B4 put before
//!   the Label, `0x004C35F0`), ProductResRef (ItemCreated) and, from that template (0x007532E0), ProductName
//!   (LocalizedName), ProductIcon (its Icon, else bitm_base's), ProductDescription and ProductAbilityID (AbilityID); one
//!   `Ingredient` (0x007273C0, ctor 0x00725E70) per CountN above 0: its tag, Name and Icon from the template of that name,
//!   Need the count. Then `CountIngredientsMessage` (0x007262D0): each ingredient's Have is the backpack's count of it,
//!   and HaveAllIngredients is 1 unless some Have is below its Need.
//! - The count (0x007615F0): over the party backpack's items (the `Inventory`'s +8, its plot items too), those whose tag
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

use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::world::World;
use crate::world::game::Data;

/// crafting_recipes (m2da_base's id, the movie's `_2DA.TABLE_CRAFTING_RECIPES`).
pub const TABLE_RECIPES: i32 = 144;
/// crafting_recipe_types, the screen's group headers.
pub const TABLE_RECIPE_TYPES: i32 = 145;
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

/// The recipe's Name as the screen shows it: the StrRef's text, or "?" and the Label for a StrRef of 0.
pub fn recipe_name(data: &dyn Data, row: &RecipeRow) -> String {
    if row.strref != 0
        && let Some(text) = data.string(row.strref)
    {
        return text;
    }
    format!("?{}", row.label)
}

/// The rows the screen lists: each known recipe's, in the order known, that has a product (0x007276E0).
pub fn listed(data: &dyn Data, world: &World) -> Vec<RecipeRow> {
    world
        .recipes
        .iter()
        .filter_map(|&id| recipe_row(data, id))
        .filter(|r| !r.product.is_empty())
        .collect()
}

/// The party backpack's items, in order, its plot items too: `Backpack::CountByTag` (0x007615F0) and `FindByTag` (0x007613A0)
/// walk the container's whole item list with no filter (0x0073FF6C), the plot flag being only a filter the screens apply.
fn backpack(world: &World) -> Vec<u32> {
    world
        .get(world.party())
        .map(|p| p.inventory.clone())
        .unwrap_or_default()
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
    use crate::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::world::ObjectType;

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
        assert_eq!(listed.len(), 1, "recipe 2 has no product");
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

    /// The module's script in the CraftItem tests.
    const MODULE_SCRIPT: &str = "module_core";

    struct ModuleScripts(std::sync::Arc<crate::vm::machine::Script>);

    impl crate::vm::events::Scripts for ModuleScripts {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::vm::machine::Script>> {
            (name == MODULE_SCRIPT).then(|| self.0.clone())
        }
    }

    /// The module's script: prints its event's type, creator, target and object 0, one line each.
    fn module_script() -> ModuleScripts {
        use crate::vm::commands::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, INT_TO_STRING,
            OBJECT_TO_STRING, PRINT_STRING,
        };
        use crate::vm::machine::{Op, Script};
        use crate::vm::value::Value;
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
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::{Functions, ItemData, ItemTemplate, OBJECT_INVALID, ObjectType};

    /// `Backpack::CountByTag` walks the container's whole item list with no filter (0x0073FF6C): a plot item with the tag counts, and
    /// the tag is compared exactly (a tag that differs only in case does not).
    #[test]
    fn craft_recipe_0x0073fe00_counts_plot_items_and_compares_tags_exactly() {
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
        assert_eq!(Functions::new(&mut w).backpack_count("elfroot"), 2);
    }
}
