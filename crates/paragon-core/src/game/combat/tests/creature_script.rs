//! Tests of the creature script commands that stand alone: moving, tactics, overlay animation, cleared properties.

use super::*;

/// IsMoving (0x00666550): a creature is moving when its mover's state (+0xB20) is not 0 (0x0066658D), a move command or
/// not; one object popped (0x00666563) and one int pushed (0x0066659F).
#[test]
fn is_moving_reads_the_movers_state_not_the_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(c)]), [I(0)]);
    w.set_moving(c, true);
    assert_eq!(
        call(&mut w, c, IS_MOVING, &[O(c)]),
        [I(1)],
        "following, fleeing or turning in place"
    );
    w.set_moving(c, false);
    w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::MOVE_TO_LOCATION,
        ..Default::default()
    });
    assert_eq!(
        call(&mut w, c, IS_MOVING, &[O(c)]),
        [I(0)],
        "a move command alone is not the state"
    );
}

/// IsMoving (0x00666550): anything `GetCreatureById` (0x005D58C0) does not find a creature for answers 0 (the JZ at
/// 0x00666589 leaves ESI's 0), even with its id among the movers.
#[test]
fn is_moving_answers_0_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.set_moving(p, true);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(p)]), [I(0)], "a placeable");
    w.set_moving(OBJECT_INVALID, true);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(OBJECT_INVALID)]), [I(0)], "no object");
    w.set_moving(9_999, true);
    assert_eq!(call(&mut w, c, IS_MOVING, &[O(9_999)]), [I(0)], "an id with no object");
}

/// ClearCreatureProperties: health 1, the bases and currents to their defaults, the modifiers kept.
#[test]
fn clear_creature_properties_resets_the_bases_and_currents_and_keeps_the_modifiers() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(40)]);
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(55)]);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(25)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(5.0), I(MODIFIER.number())],
    );
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(25)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(50.0), I(BASE.number())],
    );
    call(&mut w, c, CLEAR_CREATURE_PROPERTIES, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_HEALTH, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, DEPRECATED_GET_MAX_HEALTH, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]), [I(5)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(0)]);
    w.properties_mut(c).unwrap().store(HEALTH, CURRENT, 0.0);
    assert_eq!(
        call(&mut w, c, CAN_USE_CONDITIONED_ABILITY, &[O(c), I(10), I(-1)]),
        [I(1)]
    );
}

/// The party's alert for tactics slots comes from `SetNumTactics` (0x0066D6B9), which tells of the slots gained when
/// asked to.
#[test]
fn tactics_slots_tell_the_party_when_asked() {
    use crate::gui::AlertRequest::TacticsSlots;
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, 2);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(6), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(6), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(5), I(0)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(3), I(1)]);
    call(&mut w, c, SET_NUM_TACTICS, &[O(c), I(8), I(1)]);
    assert_eq!(
        crate::gui::interface_queues::take_alert_requests(&mut w),
        [
            TacticsSlots { creature: c, gained: 2 },
            TacticsSlots { creature: c, gained: 5 }
        ],
        "only a rise, only when asked: not the same count, not a shrink"
    );
}

/// `PlayOverlayAnimation` (0x00659300, command 196) pops the object, the row, then the force int (0x00659315,
/// 0x0065933C, 0x00659358) and pushes nothing (0x006593AB). The object must be found (0x00659375) by `GetObjectById`
/// (0x005D5BE0), any object, not a creature alone; nothing is asked for a missing one. The force int is passed on
/// (0x00696B50's `force`) as a flag (`CMP [ESP+8],0 / SETNZ`, 0x0065938C-0x0065939C): 0 unforced, any other value
/// forced.
#[test]
fn play_overlay_animation_0x00659300_asks_the_host_for_any_object_found_with_the_force_flag() {
    let (mut w, area) = crate::test_support::world();
    let hero = w.hero();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let missing = 0x7F00_0001;
    #[rustfmt::skip]
    let asked = [
        (c, 103, 0), (c, 103, 1), (c, 103, 2), (c, 103, -1), (p, 7, 0), (missing, 55, 1), (OBJECT_INVALID, 7, 0),
    ];
    for (o, row, force) in asked {
        assert!(
            call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(o), I(row), I(force)]).is_empty(),
            "{o:#x} {force}"
        );
    }
    assert_eq!(
        crate::animation::play::additive_plays_told(&w),
        [
            (c, 103, false),
            (c, 103, true),
            (c, 103, true),
            (c, 103, true),
            (p, 7, false)
        ]
    );
}

/// A creature just made (`CCCreature::InitMembers` 0x006B4070 builds its stats with `CCCreatureStats::CCCreatureStats`
/// 0x0071E940), nothing set on it since: its perception range (+0x68) 0.0 (`FLDZ`, `FSTP` at 0x0071E970..0x0071E976),
/// no range of its own; its race (+0xB0) 0 (0x0071E9F5..0x0071E9F9); its properties freshly made
/// (`CreatureProperties::CreatureProperties` 0x00796AD0 at 0x0071EA7D), nothing stored, so each reads its default, as
/// one set and cleared again would not; no party data (+0x1B4 = 0 at 0x0071EA89), so no quickbars until it enters the
/// pool; the quickbar cursor (+0x1BC) 0 (0x0071EA99): no entry, which answers 0; uses-mana (+0x6C) false (0x0071E9B6)
/// until a class is set (`SetClass` 0x0071B070 into 0x0071A070).
#[test]
fn creature_stats_0x0071e940_start_empty() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    assert_eq!(w.creature_data(c).perception.range(), 0.0);
    assert!(w.properties(c).unwrap().is_empty());
    let mut w2 = World::default();
    let d = w2.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    assert_eq!(w.property(c, HEALTH, BASE), w2.property(d, HEALTH, BASE));
    call(
        &mut w2,
        d,
        SET_CREATURE_PROPERTY,
        &[O(d), I(HEALTH), F(40.0), I(BASE.number())],
    );
    assert_ne!(w.property(c, HEALTH, BASE), w2.property(d, HEALTH, BASE));
    assert!(!w.interface().quickbars.contains_key(&c));
    assert_eq!(w.interface().quickbar_cursor.get(&c).copied().unwrap_or(0), 0);
    let class = |w: &World| w.property(c, 27, BASE) as i32;
    assert!(!crate::game::abilities::gate::uses_mana(&MANA_CLASSES, class(&w)));
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(0)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(27), F(2.0), I(BASE.number())],
    );
    assert!(
        crate::game::abilities::gate::uses_mana(&MANA_CLASSES, class(&w)),
        "given the mana class"
    );
}

/// Fixture: cla_data (table 3) whose class 2 alone has BUsesMana.
const MANA_CLASSES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(3, "BUsesMana", 2, 1), (3, "BUsesMana", crate::test_support::ANY, 0)],
    ..crate::test_support::Tables::NONE
};
