use super::*;

/// `GUIInventory::Close` zeroes the screen's tab (+0x1F4, 0x007318C1).
#[test]
fn closing_the_inventory_puts_its_tab_back_to_the_first() {
    let mut tree = paragon_core::gui::tree::Tree::default();
    let mut world = paragon_core::world::World::default();
    tree.category = 3;
    inventory_let_go(&mut tree, &mut world);
    assert_eq!(tree.category, 0);
}

/// `GUIInventory::Close` clears the `Container` token (`ClearObject` at 0x007318ED): the container shown is let go.
#[test]
fn closing_the_inventory_lets_its_container_go() {
    let mut tree = paragon_core::gui::tree::Tree::default();
    let mut world = paragon_core::world::World::default();
    let chest = world.add(
        paragon_core::world::state::object::ObjectType::Placeable,
        "chest",
        "chest",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    world.interface_mut().open_container = Some(chest);
    inventory_let_go(&mut tree, &mut world);
    assert_eq!(world.interface().open_container, None);
    assert!(world.get(chest).is_some(), "the container itself stays");
}
