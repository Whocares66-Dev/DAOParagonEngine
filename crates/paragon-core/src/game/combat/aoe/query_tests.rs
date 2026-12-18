use super::{owned_areas_of_effect, regions::regions_at};

use crate::{
    math::{Vec2, Vec3},
    world::state::object::ObjectType,
};

/// Rekeying updates both owned AoE queries (ObjectId order) and area-indexed region lists (entry order).
#[test]
fn region_and_owned_queries_follow_rekeyed_ids() {
    let (mut world, area) = crate::test_support::world();
    let owner = world.hero();
    assert!(owned_areas_of_effect(&mut world, owner).is_empty());
    let first = world.add(ObjectType::AreaOfEffect, "first", "", area, Vec3::ZERO);
    let second = world.add(ObjectType::AreaOfEffect, "second", "", area, Vec3::ZERO);
    for id in [first, second] {
        world.aoe_mut(id).unwrap().owner = owner;
    }
    assert_eq!(owned_areas_of_effect(&mut world, owner), [first, second]);
    world.rekey(first, second + 100);
    assert_eq!(owned_areas_of_effect(&mut world, owner), [second, second + 100]);
    assert_eq!(world.region_objects(area), [second + 100, second]);
}

/// An outline is sufficient even before AoeData has ever been registered in this world.
#[test]
fn region_query_finds_triggers_without_any_aoe() {
    let (mut world, area) = crate::test_support::world();
    let hero = world.hero();
    world.set_dead_for_test(hero, false);
    world.activity_mut(hero).unwrap().active = true;
    let trigger = world.add(ObjectType::Trigger, "trigger", "", area, Vec3::ZERO);
    world.insert_trigger_outline(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    );
    assert_eq!(world.region_objects(area), [trigger]);
    assert_eq!(regions_at(&world, hero), [trigger]);
}
