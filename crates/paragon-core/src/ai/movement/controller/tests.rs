mod interaction;
mod obstacles;
mod placement;

use super::obstacles;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use std::collections::HashMap;

/// Where the creatures `walker`'s step toward (1, 0) meets stand.
fn met(w: &mut World, walker: u32) -> Vec<Vec3> {
    let f = crate::scripting::delivery::functions(w);
    obstacles(
        f.game.world,
        f.game.tables(),
        walker,
        &HashMap::new(),
        Vec2::new(1.0, 0.0),
    )
    .iter()
    .map(|(at, _)| *at)
    .collect()
}

/// Whether `walker`'s step meets `other` where it stands.
fn meets(w: &mut World, walker: u32, other: u32) -> bool {
    let at = w.place(other).unwrap().position;
    met(w, walker).contains(&at)
}

/// The frame's rebuild of the area's creature trees, every creature in every room.
fn rebuild(w: &mut World) {
    crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
}

/// `CCCreature::SetVisible` (0x006AA890) at once.
fn set_visible(w: &mut World, c: u32, shown: bool) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, c, shown, 0.0, 0.0);
}
