use super::{owned_areas_of_effect, regions::region_candidates};

use crate::{math::Vec3, world::state::object::ObjectType};

/// Query iteration order changes with archetypes and rekeys; scans must still use ObjectId order.
#[test]
fn region_and_owned_queries_follow_rekeyed_ids() {
    let (mut world, area) = crate::test_support::world();
    let owner = world.hero();
    let first = world.add(ObjectType::AreaOfEffect, "first", "", area, Vec3::ZERO);
    let second = world.add(ObjectType::AreaOfEffect, "second", "", area, Vec3::ZERO);
    for id in [first, second] {
        world.aoe_mut(id).unwrap().owner = owner;
    }
    world.rekey(first, second + 100);
    let expected = [second, second + 100];
    assert_eq!(owned_areas_of_effect(&world, owner), expected);
    assert_eq!(
        region_candidates(&world).iter().map(|&(id, _)| id).collect::<Vec<_>>(),
        expected
    );
}

/// An outline is sufficient even before AoeData has ever been registered in this world.
#[test]
fn region_query_finds_triggers_without_any_aoe() {
    let (mut world, area) = crate::test_support::world();
    let trigger = world.add(ObjectType::Trigger, "trigger", "", area, Vec3::ZERO);
    world.insert_trigger_outline(trigger, Vec::new());
    assert_eq!(
        region_candidates(&world),
        [(trigger, world.entity_of(trigger).unwrap())]
    );
}
