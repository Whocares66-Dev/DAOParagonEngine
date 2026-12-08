use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::game::effects::{DURATION_TEMPORARY, TYPE_DEATH};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::{KIND, of_kind};
use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
use crate::scripting::contract_tests;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::test_support::{call, call_counted, creature, world};
use crate::world::World;
use crate::world::creature::immortal::is_immortal;
use crate::world::creature::immortal::set_immortal;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// The fixture effects on `o`, by kind.
fn kinds(w: &World, o: u32) -> Vec<i32> {
    w.effects(o)
        .unwrap()
        .iter()
        .map(|e| e.kind)
        .filter(|&k| k == KIND)
        .collect()
}

/// The command called by the hero on `target`, from the hero, duration type 1, the effect of `kind`: the stack
/// it leaves.
fn apply(w: &mut World, target: u32, kind: i32) -> Vec<Value> {
    let hero = w.hero();
    let cells = [I(1), effect_value(of_kind(kind)), O(target), F(0.0), O(hero), I(0)];
    call(w, hero, ENGINE_APPLY_EFFECT_ON_OBJECT, &cells)
}

/// 0x0065CA41-0x0065CAAA: the duration type, the effect, the target, the duration and the creator popped in
/// that order; a pop that fails (a value of another type) fails the command (0xFFFFFD81 at 0x0065CB85), nothing
/// applied.
#[test]
fn apply_effect_on_object_0x0065ca20_a_failed_pop_fails_the_command() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let good = [I(1), effect_value(of_kind(KIND)), O(c), F(0.0), O(hero), I(0)];
    assert!(contract_tests::call(&mut w, hero, ENGINE_APPLY_EFFECT_ON_OBJECT, &good).ok());
    assert_eq!(kinds(&w, c), [KIND]);
    for at in 0..good.len() {
        let mut bad = good.to_vec();
        // A string where each argument stands: no pop takes one.
        bad[at] = Value::String(Arc::from("x"));
        assert!(
            !contract_tests::call(&mut w, hero, ENGINE_APPLY_EFFECT_ON_OBJECT, &bad).ok(),
            "argument {at}"
        );
        assert_eq!(kinds(&w, c), [KIND], "argument {at}");
    }
}

/// 0x0065CAB0: the ability is popped only for more than 5 arguments; a call of 5 leaves it 0 (0x0065CA39) and
/// leaves the value under its arguments, while one of 6 stores the ability given.
#[test]
fn apply_effect_on_object_0x0065ca20_pops_the_ability_only_for_six_arguments() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let cells = || [I(1), effect_value(of_kind(KIND)), O(c), F(0.0), O(hero), I(9)];
    assert_eq!(
        call_counted(&mut w, hero, ENGINE_APPLY_EFFECT_ON_OBJECT, &cells(), 5),
        [I(9)]
    );
    assert_eq!(w.effects(c).unwrap().last().unwrap().ability, 0);
    assert!(call(&mut w, hero, ENGINE_APPLY_EFFECT_ON_OBJECT, &cells()).is_empty());
    assert_eq!(w.effects(c).unwrap().last().unwrap().ability, 9);
}

/// 0x0065CACF: a null effect returns 0 with nothing applied, after every argument is popped.
#[test]
fn apply_effect_on_object_0x0065ca20_a_null_effect_applies_nothing_after_the_pops() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let before = w.effects(c).unwrap().len();
    let left = call_counted(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &[I(1), null_effect(), O(c), F(0.0), O(hero), I(0), I(9)],
        6,
    );
    assert_eq!(left, [I(9)]);
    assert_eq!(w.effects(c).unwrap().len(), before);
}

/// 0x0065CAF4-0x0065CB07: a creature (6), a placeable (10) and an area of effect (12) take the effect; an item
/// (7), an area (which GetObjectById 0x005D5BE0 never answers) and an id of no object have it freed
/// (0x0065CB6B). No path that does not fail pushes anything (0x0065CB62, 0x0065CB7C).
#[test]
fn apply_effect_on_object_0x0065ca20_only_a_creature_placeable_or_area_of_effect_takes_it() {
    let (mut w, area) = world();
    let at = Vec3::new(1.0, 0.0, 0.0);
    let c = creature(&mut w, area, 0, at);
    let p = w.add(ObjectType::Placeable, "p", "p", area, at);
    let a = w.add(ObjectType::AreaOfEffect, "a", "a", area, at);
    let item = w.add(ObjectType::Item, "i", "i", area, at);
    for taker in [c, p, a] {
        assert!(apply(&mut w, taker, KIND).is_empty());
        assert_eq!(kinds(&w, taker), [KIND], "{taker}");
    }
    for refused in [item, area] {
        assert!(apply(&mut w, refused, KIND).is_empty());
        assert!(!kinds(&w, refused).contains(&KIND), "{refused}");
    }
    let unknown = 0x7654_3210;
    assert!(w.get(unknown).is_none());
    assert!(apply(&mut w, unknown, KIND).is_empty());
}

/// `ForScript_ApplyEffectOnObject` (0x0065CA20): only an object whose type byte is 6 (a creature), 10 (a
/// placeable), 12 (an area of effect) or 4 takes the effect (0x0065CAFB to 0x0065CB07); for another, an item
/// here, it is freed and nothing is applied.
#[test]
fn apply_effect_on_object_0x0065ca20_drops_the_effect_for_a_target_of_another_type() {
    use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    let item = w.add(
        crate::world::state::object::ObjectType::Item,
        "i",
        "i",
        area,
        Vec3::new(2.0, 0.0, 0.0),
    );
    let apply = |w: &mut World, target: u32| {
        let id = crate::world::state::engine_structures::EngineData::Effect(crate::game::effects::EffectData {
            kind: 1000,
            ..Default::default()
        });
        let effect = E(crate::scripting::value::Engine::new(0x13, id));
        // The duration type, the effect, the target, the duration, the creator, the ability.
        call(
            w,
            hero,
            ENGINE_APPLY_EFFECT_ON_OBJECT,
            &[Int(1), effect, Object(target), Float(0.0), Object(hero), Int(0)],
        );
    };
    apply(&mut w, item);
    assert!(w.effects(item).unwrap().is_empty());
    apply(&mut w, c);
    assert!(
        w.effects(c).unwrap().iter().any(|e| e.kind == 1000),
        "a creature takes it"
    );
}

/// 0x0065CB27 then 0x0065CB5C: a taken effect is prepared with the duration type, duration, creator and ability
/// popped (Prepare 0x0065C760), and is then on the target.
#[test]
fn apply_effect_on_object_0x0065ca20_prepares_the_effect_it_adds() {
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &[
            I(DURATION_TEMPORARY),
            effect_value(of_kind(KIND)),
            O(c),
            F(2.0),
            O(hero),
            I(42),
        ],
    );
    let e = w.effects(c).unwrap().last().cloned().unwrap();
    assert_eq!(
        (e.kind, e.duration_type, e.duration_ms, e.creator, e.ability),
        (KIND, DURATION_TEMPORARY, 2000, hero, 42)
    );
}

/// 0x0065CB34-0x0065CB52: a death effect on a taken target whose slot 0x168 answers non-zero has slot 0x16C(0)
/// called, a creature's (Health's minimum back to 0) and a placeable's alike, so it is mortal when the death
/// lands.
#[test]
fn apply_effect_on_object_0x0065ca20_a_death_effect_clears_an_immortal_target() {
    let (mut w, area) = world();
    let at = Vec3::new(1.0, 0.0, 0.0);
    let c = creature(&mut w, area, 0, at);
    let p = w.add(ObjectType::Placeable, "p", "p", area, at);
    set_immortal(&mut w, c, 1);
    w.standing_mut(p).unwrap().protection.immortal = 5;
    for target in [c, p] {
        apply(&mut w, target, TYPE_DEATH);
        assert_eq!(is_immortal(&w, target), 0, "{target}");
    }
    assert_eq!(
        w.properties(c).unwrap().minimum_current(crate::game::combat::HEALTH),
        0.0
    );
}

/// 0x0065CB34 `JNZ` and 0x0065CB44 `JZ`: another effect on an immortal target leaves it immortal, and a death
/// effect on a mortal one calls no slot 0x16C (nothing is written).
#[test]
fn apply_effect_on_object_0x0065ca20_leaves_the_immortal_flag_otherwise() {
    let (mut w, area) = world();
    let at = Vec3::new(1.0, 0.0, 0.0);
    let immortal = w.add(ObjectType::Placeable, "p", "p", area, at);
    let mortal = w.add(ObjectType::Placeable, "q", "q", area, at);
    w.standing_mut(immortal).unwrap().protection.immortal = 5;
    apply(&mut w, immortal, KIND);
    apply(&mut w, mortal, TYPE_DEATH);
    assert_eq!(w.standing(immortal).unwrap().protection.immortal, 5);
    assert_eq!(w.standing(mortal).unwrap().protection.immortal, 0);
}
