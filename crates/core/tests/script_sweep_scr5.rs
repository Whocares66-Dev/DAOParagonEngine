//! Contracts of script commands the Scripting sweep's fifth porter ported, through the script machine's public entry point.

mod common;

use common::{call, creature, world};
use paragon_core::ObjectType;
use paragon_core::Value::{Engine as E, Float as F, Int as I, Object as O};
use paragon_core::script_commands::{
    ENGINE_APPLY_EFFECT_ON_OBJECT, EVENT as EVENT_COMMAND, GET_COMBAT_STATE, GET_CREATURE_TREASURE_CATEGORY,
    GET_EVENT_OBJECT, GET_PLACEABLE_POPUP_TEXT, PLAY_ADDITIVE_ANIMATION, SET_ABILITY_RESULT, SET_COMBAT_STATE,
    SET_PARTY_LEADER,
};

/// `SetCombatState` (0x0065DD60, command 525) and `GetCombatState` (0x0065DDD0, 526): GetCreatureById answers null for a
/// placeable (0x0065DDB6, 0x0065DE0C), so nothing is stored and the getter answers 0.
#[test]
fn set_get_combat_state_0x0065dd60_leave_a_non_creature_alone() {
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    call(&mut w, hero, SET_COMBAT_STATE, &[O(p), I(1)]);
    assert!(!w.get(p).unwrap().state.contains_key("combat_state"));
    w.get_mut(p).unwrap().state.insert("combat_state", 1);
    assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
}

/// `GetCreatureTreasureCategory` (0x0065F430, command 315): a non-creature answers 0 (0x0065F464).
#[test]
fn get_creature_treasure_category_0x0065f430_answers_0_for_a_non_creature() {
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    w.get_mut(p).unwrap().state.insert("treasure_category", 7);
    assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(p)]), [I(0)]);
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    w.get_mut(c).unwrap().state.insert("treasure_category", 7);
    assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(7)]);
}

/// `GetEventObject` (0x00650990, command 117): an index past the list gives what CDataArrays::GetObject answers for it,
/// -1, pushed as it is (0x006509DB), not OBJECT_INVALID.
#[test]
fn get_event_object_0x00650990_past_the_list_gives_minus_one() {
    use paragon_core::{Functions, Machine, Op, Script};
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, [0.0; 3]);
    let ops = vec![
        Op::Const(I(0)),
        Op::Const(I(1)),
        Op::Action {
            command: EVENT_COMMAND,
            args: 1,
        },
        Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = me;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [O(u32::MAX)]);
}

/// `ApplyEffectOnObject` (0x0065CA20, command 597): the ability int is popped only for more than 5 arguments (0x0065CAB5); a
/// call of 5 leaves the ability 0 and takes nothing that belongs to the caller.
#[test]
fn apply_effect_on_object_0x0065ca20_pops_the_ability_only_for_six_arguments() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    let id = w.keep(paragon_core::EngineData::Effect(paragon_core::EffectData {
        kind: 1000,
        ..Default::default()
    }));
    let effect = E(paragon_core::Engine { kind: 0x13, id });
    // The duration type, the effect, the target, the duration, the creator; a value under them is the caller's.
    let left = call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &[I(1), effect, O(c), F(0.0), O(hero)],
    );
    assert!(left.is_empty());
    let e = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.kind == 1000)
        .cloned()
        .unwrap();
    assert_eq!(e.ability, 0);
}

/// `SetAbilityResult` (0x0065E050, command 715): the projectile target is popped only for more than 2 arguments (0x0065E09D); a
/// call of 2 runs and leaves the stack alone.
#[test]
fn set_ability_result_0x0065e050_pops_the_projectile_target_only_for_three_arguments() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    assert!(call(&mut w, hero, SET_ABILITY_RESULT, &[O(c), I(4)]).is_empty());
}

/// `SetPartyLeader` (0x00636180, command 625): the leader found is taken out of the active list and put at index 0 once
/// (0x00636214), so the one it displaced stays at index 1: A then B leaves B, A, the rest, and a later join goes to the end.
#[test]
fn set_party_leader_0x00636180_reorders_the_stored_active_list_once() {
    use paragon_core::{members_in_order, restore_follower_state};
    let (mut w, area) = world();
    let hero = w.hero();
    restore_follower_state(&mut w, hero, 1);
    let m: Vec<u32> = (0..3)
        .map(|i| {
            let c = creature(&mut w, area, 0, [i as f32, 0.0, 0.0]);
            restore_follower_state(&mut w, c, 1);
            c
        })
        .collect();
    assert_eq!(members_in_order(&w), [hero, m[0], m[1], m[2]]);
    call(&mut w, hero, SET_PARTY_LEADER, &[O(m[0])]);
    assert_eq!(members_in_order(&w), [m[0], hero, m[1], m[2]]);
    call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
    assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1]]);
    // Already first: the list is left alone.
    call(&mut w, hero, SET_PARTY_LEADER, &[O(m[2])]);
    assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1]]);
    let late = creature(&mut w, area, 0, [9.0, 0.0, 0.0]);
    restore_follower_state(&mut w, late, 1);
    assert_eq!(members_in_order(&w), [m[2], m[0], hero, m[1], late]);
}

/// `ApplyEffectOnObject` (0x0065CA20): a death effect (type 7, 0x0065CB34) on any taken target whose slot 0x168 answers non-zero
/// has slot 0x16C(0) called (0x0065CB52), a placeable's too: its immortal int goes to 0.
#[test]
fn apply_effect_on_object_0x0065ca20_a_death_effect_clears_a_placeables_immortal() {
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, [1.0, 0.0, 0.0]);
    w.get_mut(p).unwrap().state.insert("immortal", 5);
    let id = w.keep(paragon_core::EngineData::Effect(paragon_core::EffectData {
        kind: 7,
        ..Default::default()
    }));
    let effect = E(paragon_core::Engine { kind: 0x13, id });
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &[I(1), effect, O(p), F(0.0), O(hero), I(0)],
    );
    assert_eq!(w.get(p).unwrap().state.get("immortal").copied(), Some(0));
}

/// `PlayOverlayAnimation` (0x00659300, command 196): the object must be found (0x006593A6) and the force int is passed on
/// (0x00696B50's `force`); nothing is asked for a missing object.
#[test]
fn play_overlay_animation_0x00659300_asks_the_host_with_the_force_flag() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(c), I(103), I(1)]);
    call(&mut w, hero, PLAY_ADDITIVE_ANIMATION, &[O(0x7F00_0001), I(103), I(1)]);
    assert_eq!(w.additive_animations, [(c, 103, true)]);
}

/// A host with a talk table of one string.
struct Talk;

impl paragon_core::Data for Talk {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == 77).then(|| "Pull the lever".to_string())
    }
}

/// `GetPlaceablePopupText` (0x0065F2E0, command 356): the placeable's LocPopupText, resolved through the talk table when asked
/// (0x0065F35D), where it was always empty.
#[test]
fn get_placeable_popup_text_0x0065f2e0_resolves_the_loc_string() {
    use paragon_core::{Functions, Machine, Op, Script, Value};
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    w.get_mut(p).unwrap().state.insert("popup_strref", 77);
    let ops = vec![
        Op::Const(O(p)),
        Op::Action {
            command: GET_PLACEABLE_POPUP_TEXT,
            args: 1,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let mut f = Functions::new(&mut w);
    f.data = Some(&Talk);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [Value::String("Pull the lever".into())]);
}
