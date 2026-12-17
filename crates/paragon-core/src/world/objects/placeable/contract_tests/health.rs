//! A placeable's health (`SetCurrentHealth` 0x0074E8E0) and what its death does: the interactive byte of an empty one,
//! and the collision of a type removed when dead, beside a door's collision (`SetCollisionBlocking` 0x0074D350 from
//! `UpdateDoorCollision` 0x0074E850).

use super::*;
use crate::scripting::commands::names::{GET_HEALTH, SET_PLACEABLE_HEALTH};
use crate::world::objects::placeables::set_placeable_current_health;
use crate::world::objects::placeables::{placeable_shapes, set_collision_blocking};

/// A placeable alive (health 5), active, interactive and holding nothing, at the origin of an area of its own.
fn alive() -> (World, u32) {
    let mut w = World::default();
    let p = standing(&mut w, 0, 0);
    standing_of(&mut w, p).interaction.interactive = true;
    (w, p)
}

/// When a placeable's health is set, the placeable shall immediately hold it as given, with no clamp to its maximum or
/// to 0, GetHealth answering it. [SetCurrentHealth 0x0074E8E0: 0x0074E92F; SETHEALTH 0x0065A250]
#[test]
fn a_placeables_health_is_kept_unclamped() {
    let (mut w, p) = alive();
    words(&mut w, p).durability.max_health = 10;
    for health in [50, 25, -7, 3] {
        call_with(
            &mut w,
            None,
            OBJECT_INVALID,
            SET_PLACEABLE_HEALTH,
            &[Value::Object(p), Value::Int(health)],
        );
        assert_eq!(
            call_with(&mut w, None, OBJECT_INVALID, GET_HEALTH, &[Value::Object(p)]),
            [Value::Int(health)]
        );
        if health > 10 {
            assert!(interactive(&w, p), "alive, it stays interactive");
        }
    }
}

/// When a placeable's health is set to 0 or below while it holds no item, the placeable shall immediately clear its
/// interactive byte; one holding an item, or a health above 0, shall leave the byte. [SetCurrentHealth 0x0074E8E0:
/// 0x0074E8EA, 0x0074E8F9, 0x0074E900, 0x0074E905, JG 0x0074E92F]
#[test]
fn an_empty_placeable_set_dead_is_not_interactive() {
    #[rustfmt::skip]
    let cases = [
        ("empty at 0", false, 1, 0, 0),
        ("empty at -1", false, 1, -1, 0),
        ("empty at -20", false, 1, -20, 0),
        ("holding an item at 0", true, 1, 0, 1),
        ("holding an item, not interactive, stays so", true, 0, -4, 0),
        ("above 0 does not make it interactive", false, 0, 1, 0),
        ("above 0 does not make it not interactive", false, 1, 8, 1),
    ];
    for (name, items, before, health, after) in cases {
        let (mut w, p) = alive();
        if items {
            held_item(&mut w, p, 1);
        }
        standing_of(&mut w, p).interaction.interactive = before != 0;
        set_placeable_current_health(&mut no_rules(&mut w).game, p, health);
        assert_eq!(interactive_byte(&w, p), after, "{}", name);
    }
    // The script command does the same.
    let (mut w, empty) = alive();
    let area = w.place(empty).unwrap().area;
    let full = made_in(&mut w, area);
    held_item(&mut w, full, 1);
    call_with(
        &mut w,
        None,
        OBJECT_INVALID,
        SET_PLACEABLE_HEALTH,
        &[Value::Object(empty), Value::Int(0)],
    );
    call_with(
        &mut w,
        None,
        OBJECT_INVALID,
        SET_PLACEABLE_HEALTH,
        &[Value::Object(full), Value::Int(-3)],
    );
    assert_eq!(
        (interactive(&w, empty), interactive(&w, full), w.health_of(full)),
        (false, true, -3)
    );
}

/// When a death effect's command takes an empty placeable's health to 0, the placeable shall clear its interactive
/// byte as any other write of its health does: the command writes it through the object's slot 0x124. [ExecuteEffect
/// 0x007AAC10: 0x007AB313-0x007AB33B; SetCurrentHealth 0x0074E8E0: 0x0074E8EA]
#[test]
fn an_empty_placeable_killed_by_a_death_effect_is_not_interactive() {
    let (mut w, p) = alive();
    crate::game::effects::death::drop_dying_health(&mut no_rules(&mut w).game, p);
    assert_eq!((w.health_of(p), interactive(&w, p)), (0, false));
}

/// Whenever a placeable's health is below 1 and its type is removed when dead, the placeable shall have its shapes off
/// (mask Items alone). Doors of kept types follow their state. [SetCurrentHealth 0x0074E8E0: 0x0074E90C,
/// 0x0074E913, 0x0074E92A; UpdateDoorCollision 0x0074E850]
#[test]
fn active_placeables_keep_collision_unless_open_or_removed_at_death() {
    // These are the host-visible mask writes. None leaves each shape's own mask in place.
    const OWN: u32 = 0x8100_0004;
    // health, active, door, blocks, removed when dead, in scene, mask
    let cases = [
        // Inactive placeables leave the scene (#242). A non-door ignores BlockVis.
        (5, false, false, false, false, false, None),
        (5, false, true, true, false, false, None),
        (5, false, true, false, false, false, None),
        (5, true, false, false, false, true, None),
        (5, true, false, true, false, true, None),
        (5, true, true, true, false, true, Some(OWN)),
        (5, true, true, false, false, true, Some(1)),
        (0, true, false, false, true, true, Some(1)),
        (-2, true, false, false, true, true, Some(1)),
        (0, true, false, false, false, true, None),
        (1, true, false, false, true, true, None),
        (0, true, true, false, true, true, Some(1)),
        (0, true, true, true, false, true, Some(OWN)),
        (1, true, true, true, true, true, Some(OWN)),
        (0, false, true, true, true, false, None),
    ];
    for (health, active, door, blocks, removed, in_scene, mask) in cases {
        let (mut w, p) = alive();
        w.activity_mut(p).unwrap().active = active;
        set_placeable_current_health(&mut no_rules(&mut w).game, p, health);
        let shapes = placeable_shapes(w.placeable(p), w.activity(p).unwrap(), door, blocks, || removed);
        let written = shapes.written_mask(|| OWN);
        // SetGroupsMask (0x0081E5F0) also overwrites the trigger twins.
        if mask == Some(1) {
            let held = crate::physics::physics_actor::shape_groups_mask(OWN, written);
            assert_eq!(held & crate::game::traps::PLACEABLE_MASK, 0);
        }
        assert_eq!(
            (shapes.in_scene(), written),
            (in_scene, mask),
            "health {health}, active {active}, door {door}, blocks {blocks}, removed {removed}"
        );
    }
}

/// SetCurrentHealth (0x0074E8E0) calls SetCollisionBlocking(false) (0x0074D350) for **any**
/// RemoveWhenDead type. Inspect the mask before a later UpdateDoorCollision can replace it.
/// The fixture uses a synthetic door type to exercise this combination.
#[test]
fn a_shut_door_removed_when_dead_loses_collision_at_death() {
    let (mut w, p, _) = stage(REMOVED_DOOR, CLOSED);
    let mask = |w: &World| {
        let blocks = crate::world::objects::door::door_blocks(w, &DOORS, p);
        placeable_shapes(w.placeable(p), w.activity(p).unwrap(), true, blocks, || true).written_mask(|| 0x8100_0004)
    };
    assert_eq!(mask(&w), Some(0x8100_0004));
    set_placeable_current_health(&mut doors(&mut w).game, p, 0);
    assert_eq!(mask(&w), Some(1));
}

/// When a door's collision is written, the door shall immediately give its shapes its own groups mask while it blocks
/// and Items (1) alone while it does not, so walkers, sight and arrows pass. [SetCollisionBlocking 0x0074D350:
/// 0x0074D382, 0x0074D39A]
#[test]
fn a_doors_mask_is_its_own_while_it_blocks_and_items_alone_while_open() {
    for own in [0x8100_0004, 0x10, 0, u32::MAX] {
        assert_eq!(set_collision_blocking(true, own), own, "blocks: {own:#x}");
        assert_eq!(set_collision_blocking(false, own), 1, "open: {own:#x}");
    }
    let open = set_collision_blocking(false, 0x8100_0004);
    assert_eq!(open & crate::ai::movement::controller::MOVE_MASK, 0);
    assert_eq!(
        open & crate::game::combat::attack::line_of_sight::CREATURE_SIGHT_MASK,
        0
    );
    assert_eq!(open & crate::game::combat::projectile::ARROW_MASK, 0);
}
