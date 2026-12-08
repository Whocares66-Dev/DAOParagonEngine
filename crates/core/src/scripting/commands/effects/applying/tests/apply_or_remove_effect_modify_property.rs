use crate::game::combat::HEALTH;
use crate::game::data_arrays::Lists;
use crate::game::effects::modify_property::ALL_ATTRIBUTES;
use crate::game::effects::script_commands::{effect_value, null_effect};
use crate::game::effects::{EffectData, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY};
use crate::math::Vec3;
use crate::scripting::commands::effects::tests_support::with_lists;
use crate::scripting::commands::names::{APPLY_EFFECT_MODIFY_PROPERTY, REMOVE_EFFECT_MODIFY_PROPERTY};
use crate::scripting::value::Value;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::properties::definitions::Row;
use crate::world::properties::definitions::Rows;
use crate::world::properties::property::Kind;
use crate::world::properties::{BASE, CURRENT, MODIFIER};
use crate::world::state::object::ObjectType;

/// An effect of `kind` whose pairs are `ints` (the properties) and `floats` (their changes).
fn pairs(kind: i32, ints: &[i32], floats: &[f32]) -> EffectData {
    EffectData {
        kind,
        ..with_lists(Lists {
            ints: ints.to_vec(),
            floats: floats.to_vec(),
            ..Lists::default()
        })
    }
}

fn effect(kind: i32, ints: &[i32], floats: &[f32]) -> Value {
    effect_value(pairs(kind, ints, floats))
}

/// A creature in an area with the hero.
fn holder() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    (w, c)
}

fn modifier(w: &World, o: u32, p: i32) -> f32 {
    w.property(o, p, MODIFIER)
}

/// 0x0066B3EE and 0x0066B3F7..0x0066B403: a null effect, or one of any type but 0x3F4 or 0x422, changes
/// nothing.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_ignores_other_effects_and_the_null() {
    let (mut w, c) = holder();
    for kind in [TYPE_DAMAGE, 0, 1013] {
        let e = effect(kind, &[5], &[2.0]);
        assert!(call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]).is_empty());
    }
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
    call(&mut w, c, REMOVE_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
    assert_eq!(modifier(&w, c, 5), 0.0);
}

/// `CMP EAX,0x422` at 0x0066B3FE: a decrease-property effect is applied as stored, its change not negated.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_takes_a_decrease_property_effect() {
    let (mut w, c) = holder();
    call(
        &mut w,
        c,
        APPLY_EFFECT_MODIFY_PROPERTY,
        &[effect(TYPE_DECREASE_PROPERTY, &[5], &[-3.0])],
    );
    assert_eq!(modifier(&w, c, 5), -3.0);
}

/// The creature cast (slot 0x10 at 0x0066B448) and its stats (+0x7C4 at 0x0066B452): a placeable, an area or no
/// object as OBJECT_SELF changes nothing, and the creature it would be meant for is not touched either.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_only_a_creature_self_is_changed() {
    let (mut w, c) = holder();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for caller in [p, area, 9999] {
        call(
            &mut w,
            caller,
            APPLY_EFFECT_MODIFY_PROPERTY,
            &[effect(TYPE_MODIFY_PROPERTY, &[5], &[2.0])],
        );
    }
    assert_eq!((modifier(&w, p, 5), modifier(&w, c, 5)), (0.0, 0.0));
}

/// `TEST EBX,EBX` at 0x0066B563 and `TEST EBP,EBP` at 0x0066B5E8: the second pair while int 1 is not 0 (a
/// negative one passes the test); the third only after the second, while int 2 is not 0.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_later_pairs_while_their_property_is_not_0() {
    let (mut w, c) = holder();
    let changes = [1.0, 2.0, 4.0];
    call(
        &mut w,
        c,
        APPLY_EFFECT_MODIFY_PROPERTY,
        &[effect(TYPE_MODIFY_PROPERTY, &[5, 0, 9], &changes)],
    );
    assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (1.0, 0.0));
    call(
        &mut w,
        c,
        APPLY_EFFECT_MODIFY_PROPERTY,
        &[effect(TYPE_MODIFY_PROPERTY, &[5, 6, 0], &changes)],
    );
    assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 2.0));
    call(
        &mut w,
        c,
        APPLY_EFFECT_MODIFY_PROPERTY,
        &[effect(TYPE_MODIFY_PROPERTY, &[5, -6, 9], &changes)],
    );
    // A negative second property is not 0: its call is made and the third pair follows.
    assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (3.0, 4.0));
}

/// 0x0066B4FA..0x0066B55B: -1000 adds the change to properties 1 to 6 alone, in any of the three slots.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_all_attributes_is_properties_1_to_6() {
    let (mut w, c) = holder();
    let e = effect(
        TYPE_MODIFY_PROPERTY,
        &[ALL_ATTRIBUTES, 9, ALL_ATTRIBUTES],
        &[1.0, 4.0, 2.0],
    );
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
    let got: Vec<f32> = (0..=7).map(|p| modifier(&w, c, p)).collect();
    assert_eq!(got, [0.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 0.0]);
    assert_eq!(modifier(&w, c, 9), 4.0);
    assert_eq!(modifier(&w, c, ALL_ATTRIBUTES), 0.0);
}

/// No validity test and no record of an earlier apply: the same effect twice adds twice, an invalid one too.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_twice_applied_is_twice_added() {
    let (mut w, c) = holder();
    let e = effect(TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, std::slice::from_ref(&e));
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
    assert_eq!(modifier(&w, c, 5), 4.0);
    let invalid = EffectData {
        invalid: true,
        ..pairs(TYPE_MODIFY_PROPERTY, &[6], &[1.0])
    };
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[effect_value(invalid)]);
    assert_eq!(modifier(&w, c, 6), 1.0);
}

/// `PUSH 0x1` at 0x0066B4F0: AddModifier's flag 1 reaches OnHealthChanged (0x006BC4B0), so a health modifier
/// that takes a creature that is not immortal from above 0 to 0 kills it with its death effect.
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_killing_health_modifier_applies_the_death_effect() {
    let mut rows = Rows::new();
    rows.insert(
        HEALTH,
        Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    let (mut w, area) = world();
    w.set_property_rows(rows);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    {
        let props = w.properties_mut(c).unwrap();
        props.store(HEALTH, BASE, 50.0);
        props.store(HEALTH, CURRENT, 50.0);
    }
    call(
        &mut w,
        c,
        APPLY_EFFECT_MODIFY_PROPERTY,
        &[effect(TYPE_MODIFY_PROPERTY, &[HEALTH], &[-50.0])],
    );
    assert!(w.creature_dead(c));
    let deaths = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
        .count();
    assert_eq!(deaths, 1);
}

/// No test of int 0 before its call (0x0066B55E): a first property of 0 does not stop the second pair, which is
/// tested on int 1 alone (0x0066B563).
#[test]
fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_first_property_of_0_does_not_stop_the_second() {
    let (mut w, c) = holder();
    let e = effect(TYPE_MODIFY_PROPERTY, &[0, 5, 6], &[1.0, 2.0, 3.0]);
    call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
    assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 3.0));
}
