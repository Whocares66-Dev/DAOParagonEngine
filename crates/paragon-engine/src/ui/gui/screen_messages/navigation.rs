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
    let mode = controller.mode();
    // Resume the original request before newer messages. Replaying only the
    // screen name would turn a deferred container into ordinary equipment.
    let waiting = {
        let mut t = tree.lock();
        if t.front_end != 2 {
            return;
        }
        if mode.is_dialog_or_cutscene() {
            None
        } else {
            t.full_screens.take_waiting()
        }
    };
    if waiting.is_none() && interface.screen_asks.is_empty() {
        return;
    }
    let talks = &*scripts.talks;
    std::mem::swap(&mut *asks, &mut interface.screen_asks);
    let status = world_map.gui_status();
    let mut needs_chains = None;
    for ask in waiting.into_iter().chain(asks.drain(..)) {
        let shown = tree.lock().show_screen_ask(ask, status, mode);
        info!("gui: {ask:?}: {shown:?}");
        // The container's own inventory is its view: shown, it keeps the container the others let go.
        if let Some(screen) = shown.filter(|_| ask != ScreenAsk::Container) {
            if interface.open_container.is_some() {
                interface.open_container = None;
            }
            if screen == Screen::Journal {
                crate::ui::journal::on_show(&tree, &plots.journal, talks);
            }
            let t = tree.lock();
            needs_chains = matches!(t.full_screens.base(), Screen::Skills | Screen::SpellsTalents)
                .then(|| t.members.get(t.selected).map(|m| m.id))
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

/// A full-screen scene a message has shown: what its show does that needs the install and the scripts. A loot panel the
/// show closed is let go (`inventory_was_up`: whether the inventory was up before it, core's
/// `Tree::shown_alone_lets_container_go`: the inventory a script's OpenInventory asked for under a conversation, shown
/// now that it is over, keeps its container); the skills' and the spells' list is made before the movie's first read
/// of it; the journal's show fills its groups (0x00708280) before the movie reads them.
pub(super) fn full_screen_shown(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    screen: Screen,
    inventory_was_up: bool,
) {
    if world.interface().open_container.is_some()
        && paragon_core::gui::tree::Tree::shown_alone_lets_container_go(screen, inventory_was_up)
    {
        world.interface_mut().open_container = None;
    }
    let selected = {
        let t = tree.lock();
        t.members.get(t.selected).map(|m| m.id)
    };
    if let Some(creature) = selected {
        abilities_chains(tree, world, install, cache, talks, creature);
    }
    if screen == Screen::Journal {
        crate::ui::journal::on_show(tree, &world.plots().journal, talks);
    }
}
