mod levels;
mod script;
mod updates;

use super::clear_ai_level;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The hero's area.
fn hero_area(w: &World) -> u32 {
    w.place(w.hero()).unwrap().area
}

/// Fixture: a living placeable (health 1) in `area`.
fn living_placeable(w: &mut World, area: u32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    w.placeable_mut(p).unwrap().durability.health = 1;
    p
}

/// Creatures in the hero's area holding no level (+0x2B0 -1) and in no list: placed, they were given one
/// (SetLocation 0x00696F90 runs `UpdateAILevel`), which `ClearAILevel` (0x0064B240) takes back.
pub(crate) fn unlevelled(w: &mut World, n: usize) -> Vec<u32> {
    let here = hero_area(w);
    (0..n)
        .map(|i| {
            let id = w.add(ObjectType::Creature, &format!("u{i}"), "", here, Vec3::ZERO);
            clear_ai_level(w, id);
            id
        })
        .collect()
}

/// The five level lists as they stand.
fn all_lists(w: &World) -> Vec<Vec<u32>> {
    (0..5).map(|l| w.slice().list(l).to_vec()).collect()
}
