//! Fixtures for the live animation adapter.
use paragon_core::world::{World, state::object::ObjectType};
pub(super) const PARTY_AREA: &str = "tst100ar";

/// The area [`PARTY_AREA`] added to `world` at the origin, its id.
pub(super) fn add_area(world: &mut World) -> u32 {
    world.add(
        ObjectType::Area,
        PARTY_AREA,
        PARTY_AREA,
        2,
        paragon_core::math::Vec3::ZERO,
    )
}

/// A world with the party placed in the area [`PARTY_AREA`] as a saved game's load places it: (world, area).
pub(super) fn party_area() -> (World, u32) {
    let mut world = World::default();
    let area = add_area(&mut world);
    paragon_core::world::transition::place_party(
        &mut world,
        area,
        paragon_core::world::transition::PartyPlacing::Loaded,
    );
    (world, area)
}

/// A world with the party in an area, and a creature of each tag in it with its follower state.
pub(super) fn party_world(members: &[(&str, i32)]) -> (World, Vec<u32>) {
    let (mut world, area) = party_area();
    let ids = members
        .iter()
        .map(|&(tag, state)| {
            let id = world.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            paragon_core::game::party::membership::set_follower_state(&mut world, id, state);
            id
        })
        .collect();
    (world, ids)
}
