//! The combat page's requirements: a creature's combat record (`CCCombatData`, 0x78 bytes at `CCCreature` +0xC60): its
//! state, its attack target, its weapons and weapon set, the scripts' two times and the kept damage effects.

use super::*;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::tests_support::{impact_effect, kept_effect};
use crate::game::combat::combat_data::KEPT_IMPACT_EFFECTS;
use crate::game::combat::combat_data::{CombatData, WeaponSet, WeaponStyle, clear_creatures_target_if_gone};
use crate::game::commands::{CLEARED, CommandData, SUCCESSFUL, WAIT};
use crate::game::effects::{EFFECT, EffectData};
use crate::scripting::commands::names::{SET_AIM_LOOP_DURATION, SET_ATTACK_DURATION, SET_ATTACK_RESULT};
use crate::scripting::value::{Engine, Value};
use crate::test_support::set_health;
use crate::world::state::engine_structures::EngineData;

/// When a creature is made, its combat record shall answer state 0, no attack target, both hands sheathed, the none
/// weapon set (-1, style 0), no times and no threat. [InitMembers 0x006B4070, CCCombatData 0x007C37A0]
#[test]
fn a_creature_is_made_out_of_combat_unarmed_and_with_no_times() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    for (case, record) in [
        ("made in the world", &w.get(c).unwrap().creature.combat),
        ("made alone", &CombatData::default()),
    ] {
        assert_eq!(record.state().script_value(), 0, "{case}");
        assert_eq!(record.attack_target(), None, "{case}");
        let hands = (
            record.main_hand_drawn(),
            record.off_hand_drawn(),
            record.weapons_drawn(),
            record.keeps_weapons_drawn(),
        );
        assert_eq!(hands, (false, false, false, false), "{case}");
        assert_eq!(
            (record.weapon_set().id(), record.weapon_style().number()),
            (-1, 0),
            "{case}"
        );
        assert_eq!((record.attack_duration_ms(), record.aim_loop_ms()), (0, 0), "{case}");
        assert!(record.threat().is_empty(), "{case}");
    }
}

/// When the weapon set record is set, the combat record shall immediately answer the set's id and the style it gives.
/// [SetWeaponSetRecord 0x007C3600]
#[test]
fn the_weapon_style_follows_the_weapon_set() {
    // (the set, its id, its style's number)
    let cases = [
        (WeaponSet::None, -1, 0),
        (WeaponSet::OneWeapon, 0, 1),
        (WeaponSet::WeaponAndShield, 1, 1),
        (WeaponSet::TwoHanded, 2, 3),
        (WeaponSet::DualWield, 3, 2),
    ];
    for (set, id, style) in cases {
        let mut record = CombatData::default();
        record.set_weapon_set(set);
        assert_eq!(
            (record.weapon_set().id(), record.weapon_style().number()),
            (id, style),
            "{set:?}"
        );
        assert_eq!(WeaponSet::of_id(id), set, "{set:?}");
        assert_eq!(WeaponStyle::of_number(style), set.style(), "{set:?}");
    }
}

/// When a script sets a creature's attack or aim-loop duration, the combat record shall immediately keep the seconds as
/// whole milliseconds truncated toward 0, and for no creature keep nothing. [ScriptCommand::SetAttackOrAimLoopDuration
/// 0x00659D30: ftol 0x00659D81, GetCreatureById 0x00659D93]
#[test]
fn the_scripts_swing_times_are_whole_milliseconds_on_a_creature() {
    // (case, the command, the seconds, a creature, the attack and aim-loop milliseconds after)
    let cases = [
        (
            "an attack duration truncated",
            SET_ATTACK_DURATION,
            1.2345,
            true,
            (1234, 0),
        ),
        (
            "an aim loop under a millisecond is none",
            SET_AIM_LOOP_DURATION,
            0.0004,
            true,
            (0, 0),
        ),
        (
            "an aim loop of half a millisecond is none",
            SET_AIM_LOOP_DURATION,
            0.0005,
            true,
            (0, 0),
        ),
        (
            "a negative time truncated toward 0",
            SET_AIM_LOOP_DURATION,
            -0.5,
            true,
            (0, -500),
        ),
        (
            "an attack duration under a millisecond is none",
            SET_ATTACK_DURATION,
            0.0009,
            true,
            (0, 0),
        ),
        ("a placeable keeps no time", SET_ATTACK_DURATION, 2.0, false, (0, 0)),
    ];
    for (case, command, seconds, creature, times) in cases {
        let mut w = World::default();
        let c = in_area(&mut w, Vec3::ZERO);
        if !creature {
            w.get_mut(c).unwrap().kind = ObjectType::Placeable;
        }
        call(&mut w, c, command, &[O(c), F(seconds)]);
        let record = &w.get(c).unwrap().creature.combat;
        assert_eq!((record.attack_duration_ms(), record.aim_loop_ms()), times, "{case}");
    }
}

/// If the scripts' attack duration is under a millisecond, then the aim shall last its own clip's length.
/// [QueueAimFireIfSeen 0x007A4DD0: the stored int tested above 0]
#[test]
fn under_a_millisecond_the_aim_keeps_its_own_length() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    call(&mut w, c, SET_ATTACK_DURATION, &[O(c), F(0.0009)]);
    let duration = w.get(c).unwrap().creature.combat.attack_duration_ms();
    assert_eq!(crate::game::swing::aim_step(1.0, duration), (1.0, 1.0));
}

/// When any command of a creature ends, the combat record shall immediately hold both of the scripts' times at 0.
/// [Commands::EndShared 0x00746900, 0x00746A74]
#[test]
fn a_commands_end_zeroes_the_scripts_times() {
    // (case, the end's status, by a clear of every command)
    let cases = [
        ("a clear of every command", CLEARED, true),
        ("a success's shared end", SUCCESSFUL, false),
    ];
    for (case, status, by_clear) in cases {
        let mut w = World::default();
        let c = in_area(&mut w, Vec3::ZERO);
        call(&mut w, c, SET_ATTACK_DURATION, &[O(c), F(0.5)]);
        call(&mut w, c, SET_AIM_LOOP_DURATION, &[O(c), F(0.25)]);
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        assert!(w.start_next(c, None).is_some(), "{case}");
        if by_clear {
            w.clear_all_commands(c);
        } else {
            let done = w.get_mut(c).unwrap().current.take().unwrap();
            w.end_shared_creature(c, &done, status);
        }
        let record = &w.get(c).unwrap().creature.combat;
        assert_eq!((record.attack_duration_ms(), record.aim_loop_ms()), (0, 0), "{case}");
    }
}

/// A hit, as the scripts' COMBAT_RESULT_HIT.
const HIT: i32 = 1;

/// The kept effects' ids in order.
fn kept_ids(w: &World, attacker: u32) -> Vec<i32> {
    w.get(attacker)
        .unwrap()
        .creature
        .combat
        .impact_effects()
        .map(|e| e.id)
        .collect()
}

/// SetAttackResult(attacker, 1, main, `result2`, off): a hit with `main`, and `off` with `result2` (the null effect for
/// none).
fn set_attack_result(w: &mut World, attacker: u32, main: EffectData, result2: i32, off: Option<EffectData>) {
    let mut handle = |e: Option<EffectData>| {
        let id = e.map_or(0, |e| w.keep(EngineData::Effect(e)));
        Value::Engine(Engine { kind: EFFECT, id })
    };
    let (main, off) = (handle(Some(main)), handle(off));
    call(
        w,
        attacker,
        SET_ATTACK_RESULT,
        &[O(attacker), I(HIT), main, I(result2), off],
    );
}

/// A scripted attacker with no kept effect, then `kept` stored in order, each effect's mark its id.
fn keeping(kept: &[i32]) -> (World, u32) {
    let (mut w, _, a, _) = crate::game::combat::attack::tests_support::fight(HIT, 0);
    for id in kept_ids(&w, a) {
        w.get_mut(a).unwrap().creature.combat.take_impact_effect(id);
    }
    for &id in kept {
        w.get_mut(a)
            .unwrap()
            .creature
            .combat
            .store_impact_effect(kept_effect(id, id as f32));
    }
    (w, a)
}

/// When SetAttackResult keeps a damage effect, the combat record shall immediately keep it last, the main hand's before
/// the off hand's, deleting the oldest while more than five are kept. [StoreImpactEffect 0x007C3840: 0x007C3852,
/// 0x007C3866, 0x007C38BB; SetAttackResult 0x0065DFA0]
#[test]
fn the_combat_record_keeps_the_five_latest_damage_effects() {
    // (case, kept before, the effects SetAttackResult stores (main, off), kept after)
    type Case = (&'static str, Vec<i32>, Vec<(i32, Option<i32>)>, Vec<i32>);
    let cases: [Case; 5] = [
        ("one more, last", vec![1, 2], vec![(3, None)], vec![1, 2, 3]),
        (
            "five kept",
            vec![],
            (1..=5).map(|i| (i, None)).collect(),
            vec![1, 2, 3, 4, 5],
        ),
        (
            "a sixth deletes the oldest",
            vec![],
            (1..=6).map(|i| (i, None)).collect(),
            vec![2, 3, 4, 5, 6],
        ),
        (
            "eight keep the latest five",
            vec![],
            (1..=8).map(|i| (i, None)).collect(),
            vec![4, 5, 6, 7, 8],
        ),
        (
            "both hands, the main first",
            vec![1, 2, 3, 4],
            vec![(5, Some(6))],
            vec![2, 3, 4, 5, 6],
        ),
    ];
    for (case, before, stored, after) in cases {
        let (mut w, a) = keeping(&before);
        for (main, off) in stored {
            let result2 = if off.is_some() { HIT } else { RESULT_MISS };
            set_attack_result(
                &mut w,
                a,
                kept_effect(main, 0.0),
                result2,
                off.map(|id| kept_effect(id, 0.0)),
            );
        }
        assert_eq!(kept_ids(&w, a), after, "{case}");
    }
    assert_eq!(KEPT_IMPACT_EFFECTS, 5);
    let (mut w, a) = keeping(&[]);
    for id in 1..=6 {
        set_attack_result(&mut w, a, kept_effect(id, id as f32), RESULT_MISS, None);
    }
    assert_eq!(
        impact_effect(&mut w, a, 1),
        EffectData::default(),
        "the deleted one is found no more"
    );
    assert_eq!(impact_effect(&mut w, a, 2), kept_effect(2, 2.0));
}

/// When a script asks GetAttackImpactDamageEffect for an id, the combat record shall immediately hand over the earliest
/// kept effect of that id and keep it no more, or an empty effect with none kept. [FindImpactEffect 0x007C36E0:
/// 0x007C36F5, 0x007C3701, 0x007C3721; GetAttackImpactDamageEffect 0x0065E180, 0x007C3770, 0x007C3790]
#[test]
fn a_kept_damage_effect_is_handed_over_once_by_its_id() {
    // (case, kept, the asks in order, the marks handed over (none for an empty effect), kept after)
    type Case = (&'static str, Vec<(i32, f32)>, Vec<i32>, Vec<Option<f32>>, Vec<i32>);
    let cases: [Case; 6] = [
        ("the effect of the id", vec![(7, 5.0)], vec![7], vec![Some(5.0)], vec![]),
        (
            "an id not kept: none, the kept stays",
            vec![(7, 5.0)],
            vec![8],
            vec![None],
            vec![7],
        ),
        ("nothing kept", vec![], vec![7], vec![None], vec![]),
        (
            "two of one id: the earlier first",
            vec![(7, 1.0), (7, 2.0)],
            vec![7, 7, 7],
            vec![Some(1.0), Some(2.0), None],
            vec![],
        ),
        (
            "the others stay",
            vec![(3, 1.0), (7, 2.0), (9, 3.0)],
            vec![7],
            vec![Some(2.0)],
            vec![3, 9],
        ),
        (
            "the later of an id left for the next ask",
            vec![(4, 1.0), (7, 2.0), (4, 3.0)],
            vec![4],
            vec![Some(1.0)],
            vec![7, 4],
        ),
    ];
    for (case, kept, asks, handed, after) in cases {
        let (mut w, a) = keeping(&[]);
        for (id, mark) in kept {
            w.get_mut(a)
                .unwrap()
                .creature
                .combat
                .store_impact_effect(kept_effect(id, mark));
        }
        for (id, want) in asks.into_iter().zip(handed) {
            let e = impact_effect(&mut w, a, id);
            match want {
                Some(mark) => assert_eq!(e, kept_effect(id, mark), "{case}"),
                None => assert_eq!(e, EffectData::default(), "{case}"),
            }
        }
        assert_eq!(kept_ids(&w, a), after, "{case}");
    }
}

/// The target a case puts before the check.
#[derive(Clone, Copy)]
enum Target {
    /// A creature of this health.
    Creature(f32),
    /// The creature destroyed since.
    Destroyed,
    /// A placeable of this health slot.
    Placeable(i32),
    /// None.
    Nobody,
}

/// When a creature's update checks its attack target, the combat record shall immediately put it back to none if no
/// object answers to it or it is dead, health at or below 0. [ClearTargetIfGone 0x007C3490, ForScript_IsDead
/// 0x00695300]
#[test]
fn the_attack_target_is_put_back_to_none_when_gone_or_dead() {
    // (case, the target, kept)
    let cases = [
        ("a target destroyed since (0x007C34A4)", Target::Destroyed, false),
        ("a dead target at 0 (0x007C34AD)", Target::Creature(0.0), false),
        ("a dead target below 0", Target::Creature(-3.0), false),
        ("a health of 0.5 is 0 truncated: dead", Target::Creature(0.5), false),
        ("a living target at 1 is kept", Target::Creature(1.0), true),
        ("a living target at 1.5 is kept", Target::Creature(1.5), true),
        ("a living target at 50 is kept", Target::Creature(50.0), true),
        (
            "a placeable of health 0 is dead (its slot 0x120)",
            Target::Placeable(0),
            false,
        ),
        ("a placeable of health 10 is kept", Target::Placeable(10), true),
        ("no target stays none", Target::Nobody, false),
    ];
    for (case, target, kept) in cases {
        let (mut w, area) = crate::test_support::world();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, a, 5.0);
        let t = match target {
            Target::Creature(health) => {
                let t = crate::test_support::creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
                set_health(&mut w, t, health);
                Some(t)
            }
            Target::Destroyed => {
                let t = crate::test_support::creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
                w.destroy(t);
                Some(t)
            }
            Target::Placeable(health) => {
                let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                w.get_mut(p).unwrap().state.insert("health", health);
                Some(p)
            }
            Target::Nobody => None,
        };
        w.get_mut(a).unwrap().creature.combat.set_attack_target(t);
        assert_eq!(
            w.get(a).unwrap().creature.combat.attack_target(),
            t,
            "{case}: the record before the check"
        );
        clear_creatures_target_if_gone(&mut w, a);
        let after = w.get(a).unwrap().creature.combat.attack_target();
        assert_eq!(after, if kept { t } else { None }, "{case}");
    }
}

/// When a creature's update checks its attack target, the combat record of another creature shall never change.
/// [ClearTargetIfGone 0x007C3490, called for the updated creature alone]
#[test]
fn the_target_check_changes_only_its_own_creatures_record() {
    let (mut w, area) = crate::test_support::world();
    let [a, b] = [0, 0].map(|group| crate::test_support::creature(&mut w, area, group, Vec3::ZERO));
    let t = crate::test_support::creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
    for c in [a, b] {
        w.get_mut(c).unwrap().creature.combat.set_attack_target(Some(t));
    }
    set_health(&mut w, t, 0.0);
    clear_creatures_target_if_gone(&mut w, a);
    assert_eq!(w.get(a).unwrap().creature.combat.attack_target(), None);
    assert_eq!(
        w.get(b).unwrap().creature.combat.attack_target(),
        Some(t),
        "until its own turn"
    );
}
