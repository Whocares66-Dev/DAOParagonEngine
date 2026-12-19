//! Creature destruction and cleanup of associated objects and effects.

use super::area_with;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// ~CCCreature (0x006BAFE0) deletes its bag only while it is flagged as a body bag
/// (0x006BB17F). The bag left by decay survives its former owner.
#[test]
fn destroying_a_creature_deletes_only_a_still_attached_body_bag() {
    for (flag, survives) in [(1, false), (0, true)] {
        let mut world = World::default();
        let area = area_with(&mut world);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
        world.creature_data_mut(c).corpse.body_bag = Some(bag);
        crate::world::objects::placeables::set_is_body_bag(&mut world, bag, flag);
        world.destroy(c);
        assert_eq!(world.get(bag).is_some(), survives, "body bag flag {flag}");
    }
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

/// `~CCPlaceable` (0x00751160): destroying the currently open container clears `open_container`, finishes GUI mode,
/// and sends `PopAllFullScreens` (`HideFullScreenGUIMessage` 0x0060B2E0); destroying an unrelated placeable leaves
/// the open container untouched.
#[test]
fn destroying_open_container_placeable_closes_container_and_hides_gui() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let open = world.add(ObjectType::Placeable, "open_chest", "chest", area, Vec3::ZERO);
    let other = world.add(ObjectType::Placeable, "other_chest", "chest", area, Vec3::ZERO);

    world.ask_and_take(crate::gui::GameMode::Gui, true);
    let ui = world.interface_mut();
    ui.open_container = Some(open);
    ui.open_container_can_add = true;
    ui.open_container_sound = Some("chest_open".to_owned());
    ui.full_screen_panel = true;
    world.forget_told::<crate::gui::PopAllFullScreens>();

    // Destroying another placeable does not close the open container.
    world.destroy(other);
    assert_eq!(world.interface().open_container, Some(open));
    assert!(world.interface().full_screen_panel);
    assert!(world.take_told::<crate::gui::PopAllFullScreens>().is_empty());
    assert!(!world.mode_finished());

    // Destroying the open container finishes GUI mode, emits PopAllFullScreens and clears container fields.
    world.destroy(open);
    assert_eq!(world.interface().open_container, None);
    assert!(!world.interface().open_container_can_add);
    assert_eq!(world.interface().open_container_sound, None);
    assert!(!world.interface().full_screen_panel);
    assert_eq!(world.take_told::<crate::gui::PopAllFullScreens>().len(), 1);
    assert!(world.mode_finished());
}

/// `~CCAreaOfEffectObject` (0x007E5770) runs `RemoveFromArea` (0x007E5670): directly destroying an AOE still in an
/// area unmarks its walk-grid cells, advances grid revision, and clears creature region membership.
#[test]
fn destroying_aoe_directly_unmarks_walk_grid_and_clears_creatures() {
    use crate::ai::pathfinding::grid::{Grid, WalkGrid};
    use crate::ai::pathfinding::placeable_patch::WalkPatch;
    use crate::world::objects::walk_patch::PlaceableTypes;
    use std::sync::Arc;

    struct NoTypes;
    impl PlaceableTypes for NoTypes {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<WalkPatch>>> {
            None
        }
        fn removed_when_dead(&self, _: i32) -> bool {
            false
        }
    }

    let mut world = World::default();
    let area = area_with(&mut world);
    let grid = WalkGrid::new(Grid {
        columns: 4,
        rows: 4,
        cell_size: 1.0,
        cells: vec![0; 16],
        heights: vec![0; 16],
        sounds: vec![0; 16],
        ..Grid::default()
    });
    world.set_walk_grid(area, grid, Arc::new(NoTypes));

    let aoe = world.add(ObjectType::AreaOfEffect, "aoe", "", area, Vec3::new(1.5, 1.5, 0.0));
    world.insert_part(
        aoe,
        crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 1.0,
            stationary: true,
            ..Default::default()
        },
    );
    let c = world.add(ObjectType::Creature, "c", "", area, Vec3::new(1.5, 1.5, 0.0));
    world.creature_mut(c).unwrap().regions.push(aoe);

    if let Some(grid) = world.walk_grid_mut(area) {
        grid.mark_area_of_effect(aoe, Vec3::new(1.5, 1.5, 0.0), 1.0, |_| true);
    }
    assert!(world.walk_grid(area).unwrap().area_of_effect_marked(aoe));
    let rev_before = world.area_grids().revision();

    world.destroy(aoe);

    assert!(
        !world.walk_grid(area).unwrap().area_of_effect_marked(aoe),
        "~CCAreaOfEffectObject must unmark walk-grid cells via RemoveFromArea"
    );
    assert!(world.area_grids().revision() > rev_before);
    assert!(world.creature(c).unwrap().regions.is_empty());
}
