//! The creature's requirements: the combat state word and its change (`CCCreature::SetCombatState`), and the combat
//! data a creature is made with (`CCCombatData`).

use super::*;

fn combat_state(w: &mut World, c: u32) -> i32 {
    int(w, c, GET_COMBAT_STATE, &[O(c)])
}

/// When a script sets a creature's combat state to 1 from another value, the creature shall immediately answer 1 to
/// GetCombatState, the enter run and its command queued inside the call. [SetCombatState 0x006AE0A0, EnterCombat
/// 0x006ABA40]
#[test]
fn entering_combat_runs_inside_the_call() {
    let (mut w, area) = world();
    let c = humanoid(&mut w, area);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(combat_state(&mut w, c), 1);
    assert_eq!(w.orders(c).unwrap().commands.len(), 1, "the enter's draw queued");
}

/// When a script sets a creature's combat state from 1 to another value, the creature shall immediately answer that
/// value to GetCombatState and GetAttackTarget no object. [SetCombatState 0x006AE0A0, LeaveCombat 0x006ABBF0]
#[test]
fn leaving_combat_clears_the_attack_target_inside_the_call() {
    for to in [0, 2] {
        let (mut w, area) = world();
        let c = humanoid(&mut w, area);
        let target = creature(&mut w, area, 1, Vec3::new(2.0, 0.0, 0.0));
        call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_attack_target(Some(target));
        call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(to)]);
        assert_eq!(combat_state(&mut w, c), to, "to {to}");
        assert_eq!(
            call(&mut w, c, GET_ATTACK_TARGET, &[O(c)]),
            [O(OBJECT_INVALID)],
            "to {to}"
        );
    }
}

/// If a script sets a creature's combat state to the value it holds, then the creature shall immediately change
/// nothing: no command queued, the state as it was. [SetCombatState 0x006AE0A0: the compare at its head]
#[test]
fn the_combat_state_held_changes_nothing() {
    let (mut w, area) = world();
    let c = humanoid(&mut w, area);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(w.orders(c).unwrap().commands.len(), 1, "one enter alone");
    assert_eq!(combat_state(&mut w, c), 1);
}

/// When a script changes the combat state of a creature away from the controlled one, the creature shall immediately
/// choose its AI level again: 2 in combat state 1, -1 out of it. [SetCombatState 0x006AE0A0: UpdateAILevel slot +0x154
/// at 0x006AE0CF; CCCreature::UpdateAILevel 0x006A53E0]
#[test]
fn a_combat_state_change_chooses_the_ai_level_again() {
    let (mut w, _) = world();
    let module = w.module();
    let elsewhere = object(&mut w, module, ObjectType::Area, "b", Vec3::ZERO);
    let c = creature(&mut w, elsewhere, 0, Vec3::ZERO);
    for (state, level) in [(1, 2), (0, -1)] {
        call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(state)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), level, "state {state}");
    }
}

/// A case of a combat state set: the state, whether IsInCombat answers it, whether the threat and movement rules count
/// it as fighting.
struct Fighting {
    case: &'static str,
    state: i32,
    in_combat: bool,
    fighting: bool,
}

/// When a script sets a creature's combat state, the creature shall immediately be in combat exactly for 1, and
/// fighting for any value but 0. [SetCombatState 0x006AE0A0: InCombat +0x624 to state == 1 at 0x006AE0D7-0x006AE0EC;
/// IsInCombat 0x006A2580; the threat update's and the AI level's not-0, 0x006AB620, 0x006A53E0]
#[test]
fn a_creature_is_in_combat_for_1_alone() {
    #[rustfmt::skip]
    let steps = [
        Fighting { case: "state 1", state: 1, in_combat: true, fighting: true },
        Fighting { case: "state 2", state: 2, in_combat: false, fighting: true },
        Fighting { case: "state 0", state: 0, in_combat: false, fighting: false },
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for step in steps {
        call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(step.state)]);
        assert_eq!(
            crate::game::approach::is_in_combat(&w, c),
            step.in_combat,
            "{}",
            step.case
        );
        assert_eq!(crate::game::approach::fighting(&w, c), step.fighting, "{}", step.case);
    }
}

/// If a script sets the combat state of an object that is no creature, or of no object, then the creature shall
/// immediately store nothing, run no enter or leave and tell the host nothing. [SetCombatState 0x0065DD60:
/// GetCreatureById 0x005D58C0, the JZ at 0x0065DDB6]
#[test]
fn a_combat_state_set_on_no_creature_changes_nothing() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    crate::ai::ai_level::store_ai_level(&mut w, p, 3);
    let gone = gone(&mut w, area);
    let hero = w.hero();
    for (case, o) in [("a placeable", p), ("an area", area), ("a destroyed creature", gone)] {
        assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(o), I(1)]).is_empty(), "{case}");
    }
    for o in [p, area] {
        assert!(w.creature(o).is_none_or(|c| c.combat.state().is_out()), "{o}");
    }
    assert_eq!(crate::ai::ai_level::ai_level(&w, p), 3, "the placeable's AI level kept");
    assert!(w.combat_body.is_empty(), "the host told nothing");
}

/// When a creature is made, the creature shall immediately hold combat state 0, no attack target, its template's
/// weapons sheathed (movement mode 2), no attack or aim time and no impact effect. [CCCombatData::CCCombatData
/// 0x007C37A0: +0 at 0x007C37F9, +4 -1 at 0x007C37FB, +0xA at 0x007C3808, +0x60 and +0x64 at 0x007C380E and 0x007C3814,
/// the vector +0x68 at 0x007C37EB; GetMovementMode 0x00745250]
#[test]
fn a_creature_is_made_out_of_combat_with_nothing_set() {
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(combat_state(&mut w, c), 0);
    assert!(!crate::game::approach::is_in_combat(&w, c));
    assert_eq!(call(&mut w, c, GET_ATTACK_TARGET, &[O(c)]), [O(OBJECT_INVALID)]);
    assert_eq!(crate::ai::drive::creature_movement_mode(&w, c), 2);
    let data = &crate::test_support::creature_data(w.get(c).unwrap()).combat;
    assert_eq!((data.attack_duration_ms(), data.aim_loop_ms()), (0, 0));
    let swing = crate::game::combat::attack::swing::swing_timing(data.attack_duration_ms(), Some(1.0), 1.5);
    assert_eq!(swing.speed, 1.0, "a swing plays its clip at its own length");
    assert_eq!(data.impact_effects().count(), 0);
}
