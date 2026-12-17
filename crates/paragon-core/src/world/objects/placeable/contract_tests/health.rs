//! A placeable's health (`SetCurrentHealth` 0x0074E8E0) and what its death does: the interactive byte of an empty one,
//! and the collision of a type removed when dead, beside a door's collision (`SetCollisionBlocking` 0x0074D350 from
//! `UpdateDoorCollision` 0x0074E850).

use super::*;
use crate::scripting::commands::names::{GET_HEALTH, SET_PLACEABLE_HEALTH};
use crate::world::objects::placeables::set_placeable_current_health;
use crate::world::objects::placeables::{DOOR_OPEN_MASK, Shapes, placeable_shapes, set_collision_blocking, shapes_of};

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
    for health in [50, 25] {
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
    }
    assert!(interactive(&w, p), "alive, it stays interactive");
    for health in [-7, 3] {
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
/// (mask Items alone), a door excepted, whose shapes follow its state. [SetCurrentHealth 0x0074E8E0: 0x0074E90C,
/// 0x0074E913, 0x0074E92A; UpdateDoorCollision 0x0074E850]
#[test]
fn a_dead_placeable_of_a_removed_type_loses_its_collision_and_a_door_keeps_its_states() {
    struct Case {
        name: &'static str,
        health: i32,
        active: bool,
        door: bool,
        blocks: bool,
        removed: bool,
        shapes: Shapes,
    }
    #[rustfmt::skip]
    const fn row(name: &'static str, health: i32, active: bool, door: bool, blocks: bool, removed: bool, shapes: Shapes) -> Case {
        Case { name, health, active, door, blocks, removed, shapes }
    }
    #[rustfmt::skip]
    let cases = [
        row("dead at 0, removed type", 0, true, false, false, true, Shapes::Dead),
        row("dead below 0, removed type", -2, true, false, false, true, Shapes::Dead),
        row("dead, kept type", 0, true, false, false, false, Shapes::Own),
        row("alive, removed type", 1, true, false, false, true, Shapes::Own),
        row("a dead door that blocks", 0, true, true, true, true, Shapes::Door { blocks: true }),
        row("a dead door that does not block", 0, true, true, false, true, Shapes::Door { blocks: false }),
        row("a dead door of a kept type", 0, true, true, true, false, Shapes::Door { blocks: true }),
        row("an alive door", 1, true, true, true, true, Shapes::Door { blocks: true }),
        row("inactive and dead: off", 0, false, true, true, true, Shapes::Off),
    ];
    for case in cases {
        let (mut w, p) = alive();
        w.activity_mut(p).unwrap().active = case.active;
        set_placeable_current_health(&mut no_rules(&mut w).game, p, case.health);
        assert_eq!(
            placeable_shapes(w.placeable(p), w.activity(p).unwrap(), case.door, case.blocks, || case
                .removed),
            case.shapes,
            "{}",
            case.name
        );
    }
    let (mut w, p) = alive();
    set_placeable_current_health(&mut no_rules(&mut w).game, p, 0);
    assert!(
        !interactive(&w, p),
        "an empty dead placeable of a removed type takes both sides"
    );
}

/// Open item 3: whenever a placeable is active, the placeable shall have its own shapes, a door those of its state, and
/// an inactive one none. [UpdateDoorCollision 0x0074E850; #242, seen in the original game]
#[test]
fn open_item_3_a_placeables_shapes_follow_its_activity_and_a_doors_state() {
    #[rustfmt::skip]
    let cases = [((false, false, false), Shapes::Off), ((false, true, true), Shapes::Off), ((false, true, false), Shapes::Off), ((true, false, false), Shapes::Own), ((true, false, true), Shapes::Own), ((true, true, true), Shapes::Door { blocks: true }), ((true, true, false), Shapes::Door { blocks: false })];
    for ((active, door, blocks), shapes) in cases {
        assert_eq!(
            shapes_of(active, door, blocks),
            shapes,
            "active {active}, door {door}, blocks {blocks}"
        );
    }
}

/// When a door's collision is written, the door shall immediately give its shapes its own groups mask while it blocks
/// and Items (1) alone while it does not, so walkers, sight and arrows pass. [SetCollisionBlocking 0x0074D350:
/// 0x0074D382, 0x0074D39A]
#[test]
fn a_doors_mask_is_its_own_while_it_blocks_and_items_alone_while_open() {
    for own in [0x8100_0004, 0x10, 0, u32::MAX] {
        assert_eq!(set_collision_blocking(true, own), own, "blocks: {own:#x}");
        assert_eq!(set_collision_blocking(false, own), DOOR_OPEN_MASK, "open: {own:#x}");
    }
    assert_eq!(DOOR_OPEN_MASK, 1);
    let open = set_collision_blocking(false, 0x8100_0004);
    assert_eq!(open & crate::ai::movement::controller::MOVE_MASK, 0);
    assert_eq!(
        open & crate::game::combat::attack::line_of_sight::CREATURE_SIGHT_MASK,
        0
    );
    assert_eq!(open & crate::game::combat::projectile::ARROW_MASK, 0);
}

/// When a door's or a dead placeable's collision is written, the placeable shall immediately hold the one mask written
/// over every shape, its trigger twins' too, and a placeable over which nothing is written each shape's own: so an open
/// door or a removed dead placeable has no Placeables bit (4) left for the trigger report. [SetCollisionBlocking
/// 0x0074D350 -> PhysicsObject::SetGroupsMask 0x008398A0 -> PhysicsActor::SetGroupsMask 0x0081E5F0; SetCurrentHealth
/// 0x0074E8E0 at 0x0074E92A; CreateTriggerShapes 0x00820120]
#[test]
fn a_written_mask_stands_over_every_shape_and_its_twin() {
    use crate::physics::physics_actor::shape_groups_mask;
    let object = || 0x8100_0004;
    #[rustfmt::skip]
    let cases = [(Shapes::Door { blocks: true }, Some(0x8100_0004)), (Shapes::Door { blocks: false }, Some(DOOR_OPEN_MASK)), (Shapes::Dead, Some(DOOR_OPEN_MASK)), (Shapes::Own, None), (Shapes::Off, None)];
    for (shapes, written) in cases {
        assert_eq!(shapes.written_mask(object), written, "{shapes:?}");
    }
    for shapes in [Shapes::Door { blocks: false }, Shapes::Dead] {
        let held = shape_groups_mask(0x8100_0004, shapes.written_mask(object));
        assert_eq!(held & crate::game::traps::PLACEABLE_MASK, 0, "{shapes:?}");
    }
    assert!(!Shapes::Off.in_scene() && Shapes::Own.in_scene() && Shapes::Dead.in_scene());
}
