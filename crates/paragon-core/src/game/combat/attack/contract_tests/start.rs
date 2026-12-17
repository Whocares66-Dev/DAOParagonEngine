//! The attack's requirements: the command's start (`Commands::AttackStart` 0x00742FD0) and the order of its steps.

use super::*;
use crate::game::combat::attack::reach::RANGED_CAP;
use crate::game::combat::attack::tests_support::{Kit, PLAIN, ranged, start_with};
use crate::game::commands::CommandData;
use crate::test_support::world;

/// Fixture: an id no object has.
const NO_OBJECT: u32 = 9999;
/// [`KIT`]'s appearance rows: a human (`PerSpace` 0.35), one of 0.45 and one of 0.25; and its base items: a bow of the
/// kit's Range, a bow with no Range, a staff, a sword, one with no Type.
const HUMAN: i32 = 1;
const WIDE: i32 = 5;
const NARROW: i32 = 6;
const BOW: i32 = 10;
const BOW_NO_RANGE: i32 = 11;
const STAFF: i32 = 12;
const SWORD: i32 = 13;
const UNTYPED: i32 = 99;
/// [`PLAIN`]'s appearance row of a beast (its CombatModelTree combat_beast).
const BEAST: i32 = 2;

/// When an attack command starts, the attack command shall immediately write its target as the attacker's attack
/// target, living or dead; a target naming no object shall write none. [AttackStart 0x00742FD0, 0x00743038]
#[test]
fn an_attacks_start_writes_its_target_as_the_attack_target() {
    // (case, the target is the foe (else an id of no object), the foe dead, the attack target after)
    const CASES: [(&str, bool, bool, bool); 3] = [
        ("a living target", true, false, true),
        ("a dead target", true, true, true),
        ("a target naming no object", false, false, false),
    ];
    for (case, foe_target, dead, written) in CASES {
        let (mut w, area) = world();
        let me = armed(&mut w, area, HUMAN, Some(SWORD));
        let foe = armed(&mut w, area, WIDE, None);
        if dead {
            set_health(&mut w, foe, 0.0);
        }
        let target = if foe_target { foe } else { NO_OBJECT };
        w.add_command(
            me,
            CommandData {
                kind: ATTACK,
                objects: vec![target],
                ..CommandData::default()
            },
        );
        w.start_next(me, &crate::game::NoTables);
        // The target and both steps must be visible as soon as the command becomes current.
        assert_eq!(
            w.orders(me).unwrap().sub_actions.entries().len(),
            if written { 2 } else { 0 },
            "{case}"
        );
        let expected = written.then_some(foe);
        assert_eq!(w.creature_data(me).combat.attack_target(), expected, "{case}");
    }
}

/// When an attack command starts, the attack command shall immediately add its approach to the target, not yet begun;
/// an attacker that is no creature, or a target naming no object, shall start nothing. [AttackStart 0x00742FD0:
/// 0x00743006, 0x0074302C, 0x0074326E]
#[test]
fn an_attacks_start_adds_its_approach_to_the_target() {
    /// Which attacker and which target a case starts with.
    #[derive(Clone, Copy, Debug)]
    enum Who {
        Creature,
        Chest,
        NoObject,
        Invalid,
    }
    // (case, attacker, target, starts)
    const CASES: [(&str, Who, Who, bool); 5] = [
        ("a creature at a creature", Who::Creature, Who::Creature, true),
        ("a creature at a placeable", Who::Creature, Who::Chest, true),
        ("a placeable attacker", Who::Chest, Who::Creature, false),
        ("a target naming no object", Who::Creature, Who::NoObject, false),
        ("an invalid target", Who::Creature, Who::Invalid, false),
    ];
    for (case, attacker, target, starts) in CASES {
        let (mut w, area) = world();
        let me = armed(&mut w, area, HUMAN, Some(SWORD));
        let foe = armed(&mut w, area, WIDE, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::X);
        let id = |who: Who| match who {
            Who::Creature => foe,
            Who::Chest => chest,
            Who::NoObject => NO_OBJECT,
            Who::Invalid => OBJECT_INVALID,
        };
        let (from, at) = (
            if matches!(attacker, Who::Creature) {
                me
            } else {
                id(attacker)
            },
            id(target),
        );
        let step = start_with(&mut w, &KIT, from, at, &CommandData::default());
        assert_eq!(step.is_some(), starts, "{case}");
        if let Some((order, _)) = step {
            assert_eq!(order.target, at, "{case}");
        }
    }
}

/// When asked whether a creature holds a ranged weapon, the creature shall immediately answer true only for a humanoid
/// whose main-hand item is of bitm_base Type 6 or 5. [HasRangedWeapon 0x006A2AD0: 0x006A2ADE, 0x006A2AF6, 0x006A2B04,
/// 0x006A2B23, 0x006A2B2F; AttackStart 0x0074304B]
#[test]
fn a_ranged_weapon_is_a_humanoids_main_hand_bow_or_staff() {
    /// Where the item is held.
    #[derive(Clone, Copy, Debug)]
    enum Held {
        Main,
        Off,
    }
    // (case, appearance, base item, where held, tables, ranged)
    const CASES: [(&str, i32, Option<i32>, Held, bool, bool); 10] = [
        ("a bow", HUMAN, Some(BOW), Held::Main, true, true),
        ("a bow with no Range", HUMAN, Some(BOW_NO_RANGE), Held::Main, true, true),
        ("a staff", HUMAN, Some(STAFF), Held::Main, true, true),
        ("a sword", HUMAN, Some(SWORD), Held::Main, true, false),
        ("an item with no Type", HUMAN, Some(UNTYPED), Held::Main, true, false),
        ("an empty main hand", HUMAN, None, Held::Main, true, false),
        ("a bow in the off hand", HUMAN, Some(BOW), Held::Off, true, false),
        ("a beast's bow", BEAST, Some(BOW), Held::Main, true, false),
        ("a beast's staff", BEAST, Some(STAFF), Held::Main, true, false),
        ("no rules tables", HUMAN, Some(BOW), Held::Main, false, false),
    ];
    for (case, appearance, item, held, tables, expected) in CASES {
        let (mut w, area) = world();
        let c = armed(&mut w, area, appearance, item);
        if let Held::Off = held {
            let o = w.holdings_mut(c).unwrap();
            let bow = o.equipped.remove(&crate::game::items::SLOT_MAIN).unwrap();
            o.equipped.insert(crate::game::items::SLOT_OFFHAND, bow);
        }
        let data: Option<&dyn crate::world::game::Data> = if tables { Some(&PLAIN) } else { None };
        assert_eq!(ranged(&mut w, data, c), expected, "{case}");
    }
    // The start follows it: a bow's attack takes the ranged approach, a sword's and an empty hand's the melee one.
    let (mut w, area) = world();
    let foe = armed(&mut w, area, WIDE, None);
    for (item, ranged_approach) in [(Some(BOW), true), (Some(SWORD), false), (None, false)] {
        let c = armed(&mut w, area, HUMAN, item);
        let order = start_with(&mut w, &KIT, c, foe, &CommandData::default()).unwrap().0;
        assert_eq!(order.ranged.is_some(), ranged_approach, "{item:?}");
    }
}

/// When a ranged attack starts, the attack command shall immediately take the approach's range from the main-hand
/// item's Range, 65505 with none, capped at 60. [AttackStart 0x0074309D, 0x0074305D; ClampReach60 0x0069F330]
#[test]
fn a_ranged_attacks_range_is_the_weapons_capped_at_60() {
    // (case, the kit's Range, base item, the approach's range)
    const CASES: [(&str, f32, i32, f32); 4] = [
        ("under the cap", 59.5, BOW, 59.5),
        ("at the cap", 60.0, BOW, RANGED_CAP),
        ("over the cap", 75.0, BOW, RANGED_CAP),
        ("no Range", 45.0, BOW_NO_RANGE, RANGED_CAP),
    ];
    for (case, range, item, expected) in CASES {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, WIDE, None);
        let c = armed(&mut w, area, HUMAN, Some(item));
        let order = start_with(&mut w, &Kit { range }, c, foe, &CommandData::default())
            .unwrap()
            .0;
        assert_eq!(order.ranged, Some(expected), "{case}");
    }
}

/// When an attack starts, the attack command shall immediately take its approach's spaces for the command: a melee
/// approach the attacker's, a ranged one both creatures', 0 for a target no creature. [AttackStart 0x007431AB,
/// 0x007430B7; PersonalSpaces 0x00695320]
#[test]
fn an_attacks_approach_takes_its_spaces_at_the_start() {
    /// Fixture: the float tolerance of a sum of two spaces.
    const TOLERANCE: f32 = 1e-6;
    // (case, the attacker's item, the attacker's appearance, the target a creature, the spaces)
    const CASES: [(&str, i32, i32, bool, f32); 4] = [
        ("melee: the attacker's own", SWORD, HUMAN, true, 0.35),
        ("melee: a narrower attacker's own", SWORD, NARROW, true, 0.25),
        ("ranged: both creatures'", BOW, HUMAN, true, 0.35 + 0.45),
        ("ranged at a placeable: the attacker's alone", BOW, NARROW, false, 0.25),
    ];
    for (case, item, appearance, creature_target, expected) in CASES {
        let (mut w, area) = world();
        let me = armed(&mut w, area, appearance, Some(item));
        let foe = armed(&mut w, area, WIDE, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::X);
        let target = if creature_target { foe } else { chest };
        let (order, _) = start_with(&mut w, &KIT, me, target, &CommandData::default()).unwrap();
        assert!((order.spaces - expected).abs() < TOLERANCE, "{case}: {}", order.spaces);
        // An appearance changed under the command changes nothing taken.
        for c in [me, foe] {
            w.model_state_mut(c).unwrap().appearance = NARROW;
        }
        assert!((order.spaces - expected).abs() < TOLERANCE, "{case}: kept");
    }
}

/// When an attack starts, the attack command shall immediately give either approach the command's float 5 as its
/// timeout, and none for a command without it. [AttackStart 0x00743137, 0x007431DC]
#[test]
fn an_attacks_approach_times_out_at_the_commands_float_5() {
    /// Fixture: the command's float 5.
    const TIMEOUT: f32 = 2.5;
    let (mut w, area) = world();
    let foe = armed(&mut w, area, WIDE, None);
    let timed = CommandData {
        floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, TIMEOUT],
        ..CommandData::default()
    };
    for item in [BOW, SWORD] {
        let c = armed(&mut w, area, HUMAN, Some(item));
        assert_eq!(
            start_with(&mut w, &KIT, c, foe, &timed).unwrap().1,
            Some(TIMEOUT),
            "{item}"
        );
        assert_eq!(
            start_with(&mut w, &KIT, c, foe, &CommandData::default()).unwrap().1,
            None,
            "{item}"
        );
    }
}

/// When an attack is queued at a target out of reach, the attack command shall do in this order: walk, turn to the
/// target, begin the swing's clip. [AttackStart 0x00742FD0; AttackPrepare 0x007A6150]
#[test]
fn an_attack_approaches_then_turns_then_swings() {
    let (mut s, a, t) = fight(FAR);
    s.fighters.get_mut(&a).unwrap().orientation = Some(Vec3::Y);
    attack(&mut s, a, t, HIT);
    s.frames(3);
    let asked = &s.fighters[&a].asked;
    let approaching =
        s.w.orders(a)
            .unwrap()
            .sub_actions
            .entries()
            .first()
            .map(|e| e.action.number());
    assert_eq!(approaching, Some(4), "the melee approach walks first");
    assert!(
        !asked.contains(&"turn_toward") && !asked.contains(&"play_at"),
        "{asked:?}"
    );
    // The walk brought it onto its ring place beside its target.
    let beside = match &s.w.orders(a).unwrap().sub_actions.entries()[0].action {
        crate::game::carry_out::SubAction::ApproachMelee(walk) => walk.spot.xy().extend(HERE.z),
        _ => unreachable!(),
    };
    s.w.place_mut(a).unwrap().position = beside;
    s.fighters.get_mut(&a).unwrap().here = beside;
    until_swing(&mut s, a);
    let asked = &s.fighters[&a].asked;
    let first = |what: &str| {
        asked
            .iter()
            .position(|a| *a == what)
            .unwrap_or_else(|| panic!("{what}: {asked:?}"))
    };
    assert!(first("turn_toward") < first("play_at"), "{asked:?}");
    assert_eq!(s.fighters[&a].played, [ATTACK_SWING]);
    assert_eq!(s.current(a), ATTACK);
}
