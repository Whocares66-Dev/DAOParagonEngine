use super::chains::abilities_chains;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::openers::ScreenAsk;

/// The panels' messages the scripts sent since the last frame (core's panels/openers.rs: OpenStore, ShowChantersGUI,
/// ShowCraftingGUI, OpenItemUpgradeGUI, OpenFadeMap), each handed to the GUI system once, in order, as each command's
/// `Messages::Send` does in its call; a scene shown runs what a message's show runs. Kept until the game is up.
///
/// Most screen opens are pure ECS/tree mutations handled inline; only Skills/SpellsTalents chain building defers a
/// script-capable command.
pub(in crate::ui::gui) fn script_screen_asks(
    tree: Option<Res<SharedTree>>,
    interface: Option<ResMut<paragon_core::gui::Interface>>,
    world_map: Option<Res<paragon_core::world::worldmap::WorldMap>>,
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    plots: Option<Res<paragon_core::world::plots::Plots>>,
    scripts: Option<rules::ScriptResources>,
    mut asks: Local<Vec<ScreenAsk>>,
    mut commands: Commands,
) {
    let (Some(tree), Some(mut interface), Some(world_map), Some(controller), Some(plots)) =
        (tree, interface, world_map, controller, plots)
    else {
        return;
    };
    let Some(scripts) = scripts else { return };
    if interface.screen_asks.is_empty() || tree.lock().front_end != 2 {
        return;
    }
    let talks = &*scripts.talks;
    paragon_core::gui::panels::openers::take_screen_asks_into(&mut interface, &mut asks);
    let status = world_map.gui_status();
    let mode = controller.mode();
    let mut needs_chains = None;
    for ask in asks.drain(..) {
        let shown = tree.lock().handle_screen_ask_with(&mut interface, status, mode, ask);
        info!("gui: {ask:?}: {shown:?}");
        if let Some(screen) = shown {
            if screen == Screen::Journal {
                crate::ui::journal::on_show(&tree, &plots.journal, talks);
            }
            let t = tree.lock();
            needs_chains = matches!(t.full_screens.base(), Screen::Skills | Screen::SpellsTalents)
                .then(|| t.screens_creature())
                .flatten();
        }
    }
    if let Some(creature) = needs_chains {
        let tree = tree.clone();
        commands.queue(move |world: &mut World| {
            rules::with_scripts(world, |world, install, cache, talks| {
                if let Some(talks) = talks {
                    abilities_chains(&tree, world, install, cache, talks, creature);
                }
            });
        });
    }
}

/// Initialise the shown panel before the movie's first read, whether shown by a message
/// or by GameModeGUI::Enter. The journal's show fills its groups (0x00708280).
pub(crate) fn full_screen_shown(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    screen: Screen,
) {
    let selected = tree.lock().screens_creature();
    if let Some(creature) = selected {
        abilities_chains(tree, world, install, cache, talks, creature);
    }
    if screen == Screen::Journal {
        crate::ui::journal::on_show(tree, &world.plots().journal, talks);
    }
}
