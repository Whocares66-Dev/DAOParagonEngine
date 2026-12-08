use super::chains::abilities_chains;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;

/// The panels' messages the scripts sent since the last frame (core's panels/openers.rs: OpenStore, ShowChantersGUI,
/// ShowCraftingGUI, OpenItemUpgradeGUI, OpenFadeMap), each handed to the GUI system once, in order, as each command's
/// `Messages::Send` does in its call; a scene shown runs what a message's show runs. Kept until the game is up.
///
/// Showing a scene can run scripts synchronously, so defer only when there are requests to open.
pub(in crate::ui::gui) fn script_screen_asks(
    tree: Option<Res<SharedTree>>,
    interface: Option<Res<paragon_core::gui::Interface>>,
    mut commands: Commands,
) {
    if interface.is_some_and(|interface| !interface.screen_asks.is_empty())
        && tree.is_some_and(|tree| tree.lock().front_end == 2)
    {
        commands.run_system_cached(deliver_screen_asks);
    }
}

fn deliver_screen_asks(world: &mut World, mut asks: Local<Vec<paragon_core::gui::panels::openers::ScreenAsk>>) {
    let Some(tree) = world.get_resource::<SharedTree>() else {
        return;
    };
    if !crate::ui::gui::scripts_ready(world) || tree.lock().front_end != 2 {
        return;
    }
    // Drained every frame, nearly always empty.
    if world.resource::<paragon_core::gui::Interface>().screen_asks.is_empty() {
        return;
    }
    let tree = tree.clone();
    std::mem::swap(
        &mut *asks,
        &mut world.resource_mut::<paragon_core::gui::Interface>().screen_asks,
    );
    for ask in asks.drain(..) {
        let shown = tree
            .lock()
            .handle_screen_ask(paragon_core::world::World::from_ecs_mut(world), ask);
        info!("gui: {ask:?}: {shown:?}");
        // The container's own inventory is its view: shown, it keeps the container the others let go.
        if let Some(screen) = shown.filter(|_| ask != paragon_core::gui::panels::openers::ScreenAsk::Container) {
            rules::with_scripts(world, |world, install, cache, talks| {
                if let Some(talks) = talks {
                    full_screen_shown(&tree, world, install, cache, talks, screen);
                }
            });
        }
    }
}

/// A full-screen scene a message has shown: what its show does that needs the install and the scripts. Any loot panel
/// is let go; the skills' and the spells' list is made before the movie's first read of it; the journal's show fills
/// its groups (0x00708280) before the movie reads them.
pub(super) fn full_screen_shown(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    screen: Screen,
) {
    if world.interface().open_container.is_some() {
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
