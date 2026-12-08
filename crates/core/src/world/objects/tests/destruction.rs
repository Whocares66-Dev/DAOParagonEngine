//! Creature destruction and cleanup of associated objects and effects.

use super::area_with;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature destroyed takes its body bag with it while the bag is still a body bag (+0x600, the test at 0x006BB17F in
/// the creature's destructor 0x006BAFE0).
#[test]
fn a_creature_destroyed_takes_its_body_bag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    world.creature_data_mut(c).corpse.body_bag = Some(bag);
    crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 1);
    world.destroy(c);
    assert!(world.get(bag).is_none());
}

/// `~CCCreature` (0x006BAFE0) runs `RemoveFromArea` (0x006B6E60, CALL 0x006BB143) only where `CCObject::GetArea`
/// (0x00695CD0) finds an area (0x006BB13F): the creature in one has its path cleared (0x006B6E93), one in none does
/// not.
#[test]
fn creature_destructor_0x006bafe0_takes_a_creature_out_of_its_area() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let placed = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let loose = world.add(ObjectType::Creature, "d", "d", world.module(), Vec3::ZERO);
    world.forget_told::<crate::world::state::movement_controller::PathCleared>();
    world.destroy(placed);
    world.destroy(loose);
    assert_eq!(
        world.told::<crate::world::state::movement_controller::PathCleared>(),
        [crate::world::state::movement_controller::PathCleared { creature: placed }]
    );
}

/// `~CCCreature` (0x006BAFE0) deletes its inventory (+0xBF0, 0x006BB28F) and equipment (+0xBE0, 0x006BB25F): the items
/// it holds go with it.
#[test]
fn creature_destructor_0x006bafe0_destroys_the_items_it_holds() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let item = world.add(ObjectType::Item, "i", "i", c, Vec3::ZERO);
    world.holdings_mut(c).unwrap().inventory.push(item);
    world.destroy(c);
    assert!(world.get(item).is_none());
}

/// `~CCCreature` (0x006BAFE0) ends the creature's barks (`CAmbientDialogManager::Clear(id, 0, 1)`, 0x006BB0F8),
/// the voice's fade cut, asked once.
#[test]
fn creature_destructor_0x006bafe0_ends_its_barks() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.bark_clears_mut().0.clear();
    world.destroy(c);
    let clear = crate::conversation::ambient::BarkClear::of(c, true);
    assert_eq!(world.bark_clears().0.iter().filter(|b| **b == clear).count(), 1);
}

/// `~CCCreature` (0x006BAFE0) removes the creature's visual effects with `stopGracefully` false (`PUSH EBX`, zero, at
/// 0x006BB373; `RemoveEffectsOfObject` 0x0079EC20, CALL 0x006BB37C): each is destroyed at once (`DestroyEffect`,
/// 0x0079EC8F), no cessation played, and `~CCObject`'s graceful call after it finds none. Asked once.
#[test]
fn creature_destructor_0x006bafe0_destroys_its_visual_effects_at_once() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.forget_told::<crate::game::effects::visuals::VisualOrder>();
    world.destroy(c);
    assert_eq!(
        world.visuals().removals(),
        [crate::world::state::effect_pictures::VfxRemoval {
            object: c,
            gracefully: false,
        }]
    );
}

/// The body bag (+0x790) is left where it is no longer a body bag (+0x600 zero: `JZ` at 0x006BB185 skips its delete),
/// as the decay's step leaves it.
#[test]
fn creature_destructor_0x006bafe0_leaves_a_bag_that_is_no_longer_a_body_bag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    world.creature_data_mut(c).corpse.body_bag = Some(bag);
    crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 0);
    world.destroy(c);
    assert!(world.get(bag).is_some());
}
