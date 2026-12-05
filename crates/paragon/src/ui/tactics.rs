//! The tactics screen's host: the game's tactics.gfx (the full-screen GUI `Tactics`, scene 0x17, the book's), opened by
//! the navbar's button and the key (`ToggleFullScreenGUIMessage Tactics`) over the selected character.
//!
//! The screen's rules are core's (`paragon_core::ai::tactics::screen`); this file carries the movie's calls to them
//! while the world is lent to the movies (the movies run inside `drive`, as the engine's `Messages::Send` and fscommands
//! run inside the ActionScript call): its messages and attribute writes land in the creature's own tactics at once, its
//! questions are answered from the world, and the selected member's view in the interface tree is taken again after a
//! change so the movie reads back what it wrote. Also here, what needs the install: an item template's name and icon.

use paragon_core::ai::tactics::party_tactics::PartyTactics;
use paragon_core::ai::tactics::screen::{self, TOKEN};
use paragon_core::gui::panels::crafting::ItemDisplay;
use paragon_core::gui::tree::Tree;

/// An item template's name and icon read over `out` (`ItemTemplate::ReadDisplay` 0x007532E0 over the install).
pub(crate) fn item_display<'a>(
    install: &'a daolib_sys::Index,
    talks: &'a crate::conversation::dialogue::talks::Talks,
) -> impl FnMut(&str, &mut ItemDisplay) + 'a {
    move |resref, out| crate::ui::crafting::read_template_display(install, talks, resref, out)
}

/// The selected member's view in the tree taken again from the world, after the movie changed its tactics.
fn refresh_view(tree: &mut Tree, world: &paragon_core::world::World) {
    if let Some(m) = tree.members.get_mut(tree.selected) {
        m.tactics = PartyTactics::of(world, m.id).cloned();
    }
}

/// The screen's messages (`<TOKEN>.<name> <args>`), handled on the selected creature's tactics in the world. True where it
/// was one of the six.
pub(crate) fn message(
    message: &str,
    tree: &crate::ui::gui::SharedTree,
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    if !message.starts_with(TOKEN) {
        return false;
    }
    let Some(creature) = ({
        let t = tree.0.lock().unwrap();
        t.members.get(t.selected).map(|m| m.id)
    }) else {
        return false;
    };
    let mut display = item_display(install, talks);
    let handled = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        screen::message(f, creature, message, &mut display)
    });
    if handled {
        refresh_view(&mut tree.0.lock().unwrap(), &*world);
    }
    handled
}

/// The movie's `SetValue` of a path below the tactics' token, written into the selected creature's tactics in the world.
/// True where the path was one of them.
pub(crate) fn set_value(tree: &mut Tree, world: &mut paragon_core::world::World, path: &str, value: &str) -> bool {
    let Some(rest) = path.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let Some(creature) = tree.members.get(tree.selected).map(|m| m.id) else {
        return false;
    };
    let rest: Vec<&str> = rest.split('.').collect();
    let written = screen::set_attribute(world, creature, &rest, value);
    if written {
        refresh_view(tree, world);
    }
    written
}

/// One of the screen's seven questions (`ListTactic*`) answered from the world: `_root.fsc_retval`'s ints and, for
/// targets and conditions, `_root.fsc_retval2`'s.
pub(crate) fn question(
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
    name: &str,
    args: &str,
) -> Option<(Vec<i32>, Option<Vec<i32>>)> {
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        screen::question(f.game.world, f.game.tables?, name, args)
    })
}
