//! Creature-tree population and spatial queries.

use super::area_object_fixtures::enter;
use super::{area, bare_world, object};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The hero in an area of its own, the area's creature tree to be built without it (it stands in no room): (world,
/// hero, area).
pub(super) fn tree_area() -> (World, u32, u32) {
    let mut w = bare_world();
    let hero = w.hero();
    let here = area(&mut w, "here");
    enter(&mut w, hero, here);
    (w, hero, here)
}

/// A creature alive and active at `at` in `area`.
pub(super) fn alive_in(w: &mut World, area: u32, at: Vec3) -> u32 {
    let c = object(w, area, ObjectType::Creature, "c", at);
    w.activity_mut(c).expect("the creature").active = true;
    w.set_dead_for_test(c, false);
    c
}

/// The creature trees built for the frame (`CCArea::RebuildCreatureTree` 0x00686C10), each creature in the room `rooms`
/// gives it (the rooms seen from it) unless `roomless` names it, the hero in no room.
pub(super) fn trees_built_with(w: &mut World, rooms: &dyn Fn(u32) -> crate::world::rooms::RoomMask, roomless: &[u32]) {
    let hero = w.hero();
    let out: Vec<u32> = roomless.iter().copied().chain([hero]).collect();
    crate::world::area::creature_tree::rebuild_creature_trees(w, &move |_, id, _| !out.contains(&id), &|_, id| {
        rooms(id)
    });
}

/// The creatures of `area`'s tree a sphere of `radius` about `centre` meets, asked with the rooms `query`, in the order
/// the walk meets them (`CCArea::SpatialQuerySphere` 0x00686F70).
pub(super) fn met_by(
    w: &World,
    area: u32,
    query: crate::world::rooms::RoomMask,
    centre: Vec3,
    radius: f32,
) -> Vec<u32> {
    crate::world::area::creature_tree::creatures_near(w, area, query, centre, radius, &crate::game::NO_TABLES)
}

/// `c` dead or alive, as a death or a revival leaves it.
pub(super) fn dead_or_alive(w: &mut World, c: u32, is_dead: bool) {
    w.set_dead_for_test(c, is_dead);
}
