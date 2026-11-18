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
use bevy::prelude::*;
use daolib_sys::{Item, ItemInt, ItemLoc, ItemText};
use paragon_core::game::crafting;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::crafting::{
    BITM_BASE_TABLE, ItemDisplay, TemplateFields, gui_crafting_on_show, handle_message_show_crafting_gui_message,
    read_display,
};

use paragon_core::gui::panels::crafting::CraftingView;

/// bitm_base's DefaultIcon of a base item: the fallback icon of `ItemTemplate::ReadDisplay` (0x00753475, 0x00A2CC40).
fn default_icon(install: &daolib_sys::Index, base: i32) -> Option<String> {
    install
        .worksheet_cell(BITM_BASE_TABLE, base, "DefaultIcon")
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
}

/// A template's `BaseItem` (0x00A37050 read at 0x0075344A), `None` where it has none.
pub(crate) fn template_base_item(g: &Item) -> Option<i32> {
    g.int(ItemInt::BaseItem).map(|b| b as i32)
}

/// The fields `ReadDisplay` (0x007532E0) reads of the resref's .uti, none where there is no template; the LocStrings' texts
/// through the talk tables. The exe's allocation of the file (0x0075334E), its
/// root cursor (0x00753399) and its release (0x0075363D) are the `Item`'s parse and drop here.
fn template_fields(
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    resref: &str,
) -> Option<TemplateFields> {
    let resref = resref.to_ascii_lowercase();
    let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
    install
        .read(&format!("{resref}.uti"))
        .ok()
        .and_then(|b| Item::parse(&b).ok())
        .map(|g| {
            // A LocString the template has is written even where its text comes out empty (`LocString::GetText`
            // 0x004D1EB0 after 0x0075351B, 0x007535BE): only an absent field is `None`.
            let strings = talks.strings();
            let text = |field: ItemLoc| strings.as_ref().and_then(|strings| g.loc_text(field, strings));
            TemplateFields {
                icon: g.text(ItemText::Icon),
                base_item: template_base_item(&g),
                localized_name: text(ItemLoc::LocalizedName),
                description: text(ItemLoc::Description),
                ability_id: g.int(ItemInt::AbilityID).map(|a| a as i32),
            }
        })
}

/// `ReadDisplay` (0x007532E0, paragon-core's `read_display`) over the resref's .uti, the outputs starting empty and 0 as
/// the callers' do.
fn template(
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    resref: &str,
) -> ItemDisplay {
    let mut out = ItemDisplay::default();
    read_template_display(install, talks, resref, &mut out);
    out
}

/// `ReadDisplay` (0x007532E0) over the resref's .uti, written over `out` as the caller holds it (the tactics row's own
/// name and icon, `PartyTacticEntry::RefreshItem` 0x007ACDF0): nothing written where there is no template.
pub(crate) fn read_template_display(
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    resref: &str,
    out: &mut ItemDisplay,
) {
    read_display(
        template_fields(install, talks, resref).as_ref(),
        |b| default_icon(install, b),
        out,
    );
}

/// The screen's `GUICrafting` from the world: core's `gui_crafting_on_show` (0x007276E0, then 0x007262D0), the templates
/// read from the install.
fn build(
    f: &paragon_core::scripting::commands::Functions<'_>,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    skill: i32,
) -> CraftingView {
    let recipes = gui_crafting_on_show(f, |resref| template(install, talks, resref)).unwrap_or_default();
    CraftingView { skill, recipes }
}

/// ShowCraftingGUI's screen, opened once nothing else is up and no conversation or cutscene runs (a request while it is up
/// sets its Skill, as the handler does); let go when the screen is closed.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::talks::Talks>,
    mut up: Local<bool>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if t.up(Screen::Crafting) {
        *up = true;
        if world.0.interface.crafting.is_some()
            && let Some(view) = t.crafting.as_mut()
        {
            handle_message_show_crafting_gui_message(&mut world.0.interface.crafting, Some(&mut view.skill));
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
    if world.0.interface.crafting.is_none() || t.game_mode.is_dialog_or_cutscene() || t.popup || t.any_screen() {
        return;
    }
    let Some(skill) = handle_message_show_crafting_gui_message(&mut world.0.interface.crafting, None) else {
        return;
    };
    let view = crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
        build(f, &install.0, &talks, skill)
    });
    info!(
        "gui: crafting {skill} opened: {:?}",
        view.recipes.iter().map(|r| (r.id, r.have_all())).collect::<Vec<_>>()
    );
    t.written.remove("GUICrafting.Skill");
    t.crafting = Some(view);
    t.full_screens.show_only(Screen::Crafting);
    world.0.interface.open_container = None;
}

/// The screen's CraftItem: the world's craft (crafting.rs), then the screen's recipes counted again. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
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
