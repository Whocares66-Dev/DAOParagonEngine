//! The crafting screen: the game's crafting.gfx (the full-screen GUI `Crafting`, scene 0x26, layer 3, with the book),
//! opened where a script calls ShowCraftingGUI (a crafting skill's use: skill_crafting.ncs). Which recipes it lists, what
//! each needs and making one are paragon-script's `crafting` module, read from the exe's `GUICrafting`; this file is the
//! screen: the data tree the movie reads, the request taken, the movie's messages routed.
//!
//! What was taken from where:
//! - The movie (crafting.gfx's ActionScript, FFDec export of the install's movie, class `Crafting`, also in DAOTurnBased's
//!   build/research/crafting_as): it reads `GUI.SelectedChar.ID` and `.Name`, observes `GUICrafting.Skill` (its tab: the
//!   skill's first rank, `BaseCraftingSkillOf`), counts `GUICrafting.Recipes` and groups them by each one's `.Skill` and
//!   `.Type` (crafting_recipe_types' headers), reads `.ProductName`, `.ProductIcon`, `.ProductDescription`,
//!   `.ProductAbilityID`, `.HaveAllIngredients`, `.ID` and lists `.Ingredients` (`.Name`, `.Icon`, `.Need`, `.Have`). A tab
//!   is `SetValue GUICrafting.Skill <ability>`; Create sends `GUICrafting.CraftItem <recipe ID> <selected character>` and
//!   at once reads the recipe's HaveAllIngredients again; Close sends `GUI.HideFullScreenGUI`.
//! - The engine (0x0060B300, 0x007276E0, 0x007262D0, 0x00726430: paragon-script's crafting.rs says each): the recipes are
//!   built when the scene is shown and counted again after each craft. The craft's handler runs inside the movie's send in
//!   the game; here the world's craft runs with the frame's messages, so the screen's copy is counted down as the message is
//!   sent ([`crafted_now`]) for the movie's read right after it, and rebuilt from the world once the craft is done.
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_CRAFTING (38) (gui.rs's scene_events).
//! - Eluvian's `craft` tool (DAOEluvianMCP src/core/Craft.cpp) drives the same tree in the running game: what was seen
//!   there (each recipe's Name with "?" before it, the Create's message) agrees.

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use bevy::prelude::*;
use daolib_sys::{Item, ItemInt, ItemLoc, ItemText};
use paragon_script::crafting;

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

const RECIPES: &str = "GUICrafting.Recipes";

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

/// The movie's Create, as it is sent: the screen's copy of the recipe has its ingredients counted down at once, as the
/// engine's handler has crafted and counted again before the movie reads HaveAllIngredients after its send. (The world's
/// craft runs with the frame's messages, and the screen is rebuilt from it then.) A recipe the copy cannot make is left.
pub fn crafted_now(tree: &mut crate::ui::tree::Tree, message: &str) {
    let Some(id) = message
        .strip_prefix("GUICrafting.CraftItem ")
        .and_then(|a| a.split_whitespace().next())
        .and_then(|n| n.parse::<i32>().ok())
    else {
        return;
    };
    let Some(view) = tree.crafting.as_mut() else { return };
    let Some(used) = view.recipes.iter().find(|r| r.id == id && r.have_all()).map(|r| {
        r.ingredients
            .iter()
            .map(|i| (i.tag.clone(), i.need))
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    // Every recipe that shares an ingredient sees it go, as the counts are the backpack's.
    for i in view.recipes.iter_mut().flat_map(|r| r.ingredients.iter_mut()) {
        if let Some((_, n)) = used.iter().find(|(t, _)| t.eq_ignore_ascii_case(&i.tag)) {
            i.have = (i.have - n).max(0);
        }
    }
}

/// A template's name, icon (its Icon, else bitm_base's DefaultIcon), description and AbilityID, as 0x007532E0 reads them.
fn template(
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    resref: &str,
) -> (String, String, String, i32) {
    let resref = resref.to_ascii_lowercase();
    let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
    let Some(g) = install
        .read(&format!("{resref}.uti"))
        .ok()
        .and_then(|b| Item::parse(&b).ok())
    else {
        return Default::default();
    };
    let text = |field: ItemLoc| talks.text_of(|strings| g.loc_text(field, strings)).unwrap_or_default();
    let base = g.int(ItemInt::BaseItem).unwrap_or(0) as i32;
    let icon = g
        .text(ItemText::Icon)
        .map(|i| i.trim_end_matches(".dds").to_owned())
        .filter(|i| !i.is_empty())
        .or_else(|| {
            install
                .worksheet_cell(6, base, "DefaultIcon")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
        })
        .unwrap_or_default();
    (
        text(ItemLoc::LocalizedName),
        icon,
        text(ItemLoc::Description),
        g.int(ItemInt::AbilityID).map_or(-1, |a| a as i32),
    )
}

/// The screen's `GUICrafting` from the world: the known recipes with a product, each one's ingredients counted in the
/// party's backpack (0x007276E0, then 0x007262D0).
fn build(
    f: &paragon_script::Functions<'_>,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    skill: i32,
) -> CraftingView {
    let Some(data) = f.data else {
        return CraftingView { skill, ..default() };
    };
    let recipes = crafting::listed(data, f.world)
        .into_iter()
        .map(|row| {
            let (product_name, product_icon, product_description, product_ability) =
                template(install, talks, &row.product);
            RecipeView {
                id: row.id,
                name: crafting::recipe_name(data, &row),
                kind: row.kind,
                skill: row.skill,
                // The template's name without its ".uti", as the game's tree has it (the ctor's 0x00A2A2B0, seen in play).
                product_resref: row.product.trim_end_matches(".uti").to_owned(),
                product_name,
                product_icon,
                product_description,
                product_ability,
                ingredients: row
                    .ingredients
                    .iter()
                    .map(|(tag, need)| {
                        let (name, icon, _, _) = template(install, talks, tag);
                        IngredientView {
                            tag: tag.clone(),
                            name,
                            icon,
                            need: *need,
                            have: f.backpack_count(tag),
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    CraftingView { skill, recipes }
}

/// ShowCraftingGUI's screen, opened once nothing else is up and no conversation or cutscene runs (a request while it is up
/// sets its Skill, as the handler does); let go when the screen is closed.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::Talks>,
    mut up: Local<bool>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if t.screen == Screen::Crafting {
        *up = true;
        if let Some(skill) = world.0.interface.crafting.take()
            && let Some(view) = t.crafting.as_mut()
        {
            view.skill = skill;
            t.written.remove("GUICrafting.Skill");
        }
        return;
    }
    if *up {
        *up = false;
        t.crafting = None;
        info!("gui: crafting closed");
        return;
    }
    let Some(skill) = world.0.interface.crafting else {
        return;
    };
    if t.game_mode.is_dialog_or_cutscene() || t.popup || t.any_screen() {
        return;
    }
    world.0.interface.crafting = None;
    let view = crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
        build(f, &install.0, &talks, skill)
    });
    info!(
        "gui: crafting {skill} opened: {:?}",
        view.recipes.iter().map(|r| (r.id, r.have_all())).collect::<Vec<_>>()
    );
    t.written.remove("GUICrafting.Skill");
    t.crafting = Some(view);
    t.screen = Screen::Crafting;
    t.pushed.clear();
    t.closing = false;
    t.finished = false;
    world.0.interface.open_container = None;
}

/// The screen's CraftItem: the world's craft (crafting.rs), then the screen's recipes counted again. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    if name != "GUICrafting.CraftItem" {
        return false;
    }
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    let (Some(&recipe), Some(&character)) = (n.first(), n.get(1)) else {
        return true;
    };
    // The tab the movie shows now: its own write over the scene's.
    let skill = {
        let t = tree.0.lock().unwrap();
        t.written
            .get("GUICrafting.Skill")
            .and_then(|s| s.parse().ok())
            .or(t.crafting.as_ref().map(|v| v.skill))
            .unwrap_or(0)
    };
    let (made, view) = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
        let made = crafting::craft_item(f, recipe as i32, character as u32);
        (made, build(f, install, talks, skill))
    });
    info!(
        "gui: craft {recipe} by {character}: {}",
        if made { "made" } else { "refused" }
    );
    let mut t = tree.0.lock().unwrap();
    if t.crafting.is_some() {
        t.crafting = Some(CraftingView {
            skill: t.crafting.as_ref().map_or(skill, |v| v.skill),
            ..view
        });
    }
    true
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
    fn the_movie_reads_the_recipes_and_a_create_is_counted_at_once() {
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
        let mut tree = crate::ui::tree::Tree {
            crafting: Some(v),
            ..Default::default()
        };
        crafted_now(&mut tree, "GUICrafting.CraftItem 2 130");
        assert_eq!(
            tree.crafting.as_ref().unwrap().recipes[0].ingredients[0].have,
            2,
            "2 lacks a flask"
        );
        crafted_now(&mut tree, "GUICrafting.CraftItem 1 130");
        crafted_now(&mut tree, "GUICrafting.CraftItem 1 130");
        let v = tree.crafting.as_ref().unwrap();
        assert_eq!(v.recipes[0].ingredients[0].have, 0);
        assert_eq!(
            v.recipes[1].ingredients[0].have, 0,
            "the elfroot is the backpack's, shared"
        );
        assert!(!v.recipes[0].have_all());
    }
}
