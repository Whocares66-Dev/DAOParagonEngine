//! The crafting screen: the game's crafting.gfx (the full-screen GUI `Crafting`, scene 0x26, layer 3, with the book),
//! opened where a script calls ShowCraftingGUI (a crafting skill's use: skill_crafting.ncs). Which recipes it lists, what
//! each needs and making one are paragon-core's `crafting` module, read from the exe's `GUICrafting`; this file is the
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
//! - The engine (0x0060B300, 0x007276E0, 0x007262D0, 0x00726430: paragon-core's crafting.rs says each): the recipes are
//!   built when the scene is shown and counted again after each craft. The craft's handler runs inside the movie's send in
//!   the game, and so here (gui.rs `dispatch`): the world's craft is made and the screen's recipes are counted again from
//!   the world in the same call, before the movie's read.
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_CRAFTING (38) (gui.rs's scene_events).
//! - Eluvian's `craft` tool (DAOEluvianMCP src/core/Craft.cpp) drives the same tree in the running game: what was seen
//!   there (each recipe's Name with "?" before it, the Create's message) agrees.

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use bevy::prelude::*;
use daolib_sys::{Item, ItemInt, ItemLoc, ItemText};
use paragon_core::crafting;

pub use paragon_core::panels::crafting::{CraftingView, IngredientView, RecipeView, count, get};

/// The worksheet table of bitm_base, whose `DefaultIcon` `ReadDisplay` reads (the table id pushed at 0x00753402's lookup, 0x00A2CC40).
const BITM_BASE_TABLE: i32 = 6;

/// An item template's icon as `ItemTemplate::ReadDisplay` (0x007532E0) shows it: its Icon cut at the last '.' (0x00753409, 0x00753411),
/// whatever follows it; only an absent or empty one gives bitm_base's DefaultIcon of the template's own `BaseItem` (0x00753402),
/// a live item or not. Shared by the crafting and tactics screens.
pub(crate) fn template_icon(install: &daolib_sys::Index, g: &Item) -> String {
    let base = template_base_item(g);
    g.text(ItemText::Icon)
        .filter(|i| !i.is_empty())
        .map(|i| icon_name(&i).to_owned())
        .or_else(|| {
            install
                .worksheet_cell(BITM_BASE_TABLE, base, "DefaultIcon")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
        })
        .unwrap_or_default()
}

/// A template's `BaseItem` (0x00A37050 read at 0x00753402), 0 where it has none.
pub(crate) fn template_base_item(g: &Item) -> i32 {
    g.int(ItemInt::BaseItem).unwrap_or(0) as i32
}

/// An icon's name: the text before its last '.', all of it where there is none.
fn icon_name(icon: &str) -> &str {
    icon.rsplit_once('.').map_or(icon, |(name, _)| name)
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
    let icon = template_icon(install, &g);
    (
        text(ItemLoc::LocalizedName),
        icon,
        text(ItemLoc::Description),
        // A template without an AbilityID leaves the recipe's own 0 (0x007535F5).
        g.int(ItemInt::AbilityID).map_or(0, |a| a as i32),
    )
}

/// The screen's `GUICrafting` from the world: the known recipes with a product, each one's ingredients counted in the
/// party's backpack (0x007276E0, then 0x007262D0).
fn build(
    f: &paragon_core::Functions<'_>,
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
    t.show_screen(Screen::Crafting);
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
    use super::icon_name;

    /// `ItemTemplate::ReadDisplay` (0x007532E0) cuts an Icon at its last '.' (0x00753409), whatever the extension is.
    #[test]
    fn read_display_0x007532e0_cuts_an_icon_at_its_last_dot() {
        assert_eq!(icon_name("it_sword.dds"), "it_sword");
        assert_eq!(icon_name("it_sword.tga"), "it_sword");
        assert_eq!(icon_name("it.sword.dds"), "it.sword");
        assert_eq!(icon_name("it_sword"), "it_sword");
    }
}
